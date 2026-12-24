//! What moves with the music in the player, round or over what stands where the cover is (the
//! phone's `player:coverMotion`, chosen in its Look settings: components/Spectrum.tsx,
//! spectrum/SpectrumView.kt and SpectrumExtras.kt; the window's side is ui/spectrum.slint): a
//! spectrum (bars up the foot of a cover, spokes round a record), ripples on the beats, a breath,
//! a punch, the line of the sound, the spectrum as it has gone, sparks across the player and
//! clouds of the cover's colours behind it. What is heard comes from the player's own chain
//! (`audio::spectrum`: after the equalizer and the effects, found by where the sound card is);
//! what is shown of it from one frame to the next is worked out here as the phone's view works it
//! out at each frame ([view], [extras]), at most sixty times a second as the phone's, and laid
//! down by the window where it is worked out to be, in the colours the phone picks ([colours]).
//! Its frames come from the player's `Ticking` while it plays with the player open, not held
//! still (the phone draws none of it then) and not for a tape (none of the decoration for one);
//! let go of, what is shown dies down as on the phone, then nothing is done at all, and the
//! samples are not even looked at. Kept under the phone's key, `player:coverMotion`; its
//! choices, words, numbers and where each is drawn come from the phone (data/spectrum.json).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::audio::spectrum::{BANDS, Hearing, Heard, WAVE};
use crate::settings;
use crate::{AppWindow, Motion, Spectrum, SpectrumArea, SpectrumBar, SpectrumCloud, SpectrumDot, SpectrumPicture, SpectrumPlace, SpectrumRing, Theme};
pub use jukebox_logic::face::music::*;
use extras::{Aurora, Box as Shape, CLOUDS, MOST, Round, Sparks, Waterfall};
use view::{GLOW_DP, GLOW_GROW, GROW, MIN_FRAME_NS, PUNCH_GROW, RING_LINE_DP, RING_NS, RING_REACH_DP, Shown, bright_of, eased, swung};

const SHAPED_AT: f32 = 300.;
/// What stands where the cover is, by the window's numbers.
const FACES: [&str; 3] = ["cover", "record", "cassette"];
/// The bars' and the spokes' strength, a share of 255 (SpectrumView's paints).
const BAR_ALPHA: f32 = 220.;
const SPOKE_ALPHA: f32 = 200.;
/// The line of the sound and the darker one under it: their strength, their width, and how far
/// in from the cover's edges the line ends.
const LINE_ALPHA: f32 = 235.;
const UNDER_ALPHA: f32 = 90.;
const LINE_WIDTH: f32 = 2.;
const UNDER_WIDTH: f32 = 4.5;
const LINE_EDGE: f32 = 3.;
/// How dark it is under the bars at the most, a share of 255 (Color.argb(150, 0, 0, 0)).
const SHADE_DARK: u8 = 150;
/// How bright the waterfall's needle is, a share of 255.
const NEEDLE_ALPHA: f32 = 200.;

/// Which choice is kept: the first (nothing) where none is, or one the phone does not have; or
/// as JUKEBOX_MOTION=<choice> says, for pictures, keeping nothing.
fn chosen() -> usize {
    let motions = &data().motions;
    let named = |name: &str| motions.iter().position(|motion| motion == name);
    std::env::var("JUKEBOX_MOTION").ok().and_then(|asked| named(&asked)).or_else(|| settings::read(&data().key).and_then(|kept| named(&kept))).unwrap_or(0)
}

/// The cover read for its colours (CoverColour's reading): its stops and its leading colour, and
/// the colour it shows most of (`dominant`), which what moves with the music is drawn in.
type Reading = Option<([String; 3], String, Option<String>)>;

/// Made-up music, for pictures (JUKEBOX_TONE=1): heard by the analysis alone, never by the card.
struct Tone {
    analyzer: crate::audio::spectrum::Analyzer,
    frame: u64,
    heard: Option<Heard>,
}

const TONE_RATE: u32 = 48_000;

impl Tone {
    /// A kick every half second, a chord, a lead at 1 kHz, a hi-hat on the off-beats: [seconds]
    /// more of it, looked at.
    fn hear(&mut self, seconds: f32, out: &mut Heard) -> bool {
        let count = (seconds * TONE_RATE as f32) as u64;
        let mut frames = Vec::with_capacity(count as usize * 2);
        let mut noise = self.frame.wrapping_mul(2_654_435_761) | 1;
        for n in self.frame..self.frame + count {
            let t = n as f64 / f64::from(TONE_RATE);
            let beat = t % 0.5;
            let kick = (-beat * 14.).exp() * (2. * std::f64::consts::PI * (48. + 60. * (-beat * 30.).exp()) * beat).sin();
            let chord: f64 = [220., 277.18, 329.63].iter().map(|hz| (2. * std::f64::consts::PI * hz * t).sin()).sum::<f64>() / 3.;
            let lead = (2. * std::f64::consts::PI * 1000. * t).sin() * (0.5 + 0.5 * (2. * std::f64::consts::PI * 0.5 * t).sin());
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let hat = if (t + 0.25) % 0.5 < 0.06 { ((noise % 2000) as f64 / 1000. - 1.) * (-((t + 0.25) % 0.5) * 60.).exp() } else { 0. };
            let sample = (0.55 * kick + 0.18 * chord + 0.12 * lead + 0.2 * hat) as f32;
            frames.push(sample);
            frames.push(sample);
        }
        let first = self.frame;
        self.frame += count;
        let heard = &mut self.heard;
        self.analyzer.feed(&frames, 2, first, |_, looked| *heard = Some(*looked));
        match self.heard {
            Some(heard) => {
                *out = heard;
                true
            }
            None => false,
        }
    }
}

/// The models the window draws from, kept and changed a row at a time.
#[derive(Clone)]
struct Models {
    bars: Rc<VecModel<SpectrumBar>>,
    rings: Rc<VecModel<SpectrumRing>>,
    sparks: Rc<VecModel<SpectrumDot>>,
    clouds: Rc<VecModel<SpectrumCloud>>,
}

/// A picture made for a shape, and what it was made for.
struct Made<K> {
    key: K,
    image: Image,
}

#[derive(Default)]
struct State {
    hearing: Option<Hearing>,
    tone: Option<Tone>,
    motion: usize,
    wanted: bool,
    watching: bool,
    open: bool,
    /// What the player last said (wanted, open), kept for when the window comes back from the tray.
    asked: (bool, bool),
    /// The window put away into the tray: the music plays on, nothing of this is done.
    away: bool,
    window: Option<slint::Weak<AppWindow>>,
    place: Option<SpectrumPlace>,
    shown: Shown,
    waterfall: Waterfall,
    sparks: Sparks,
    aurora: Aurora,
    heard: Heard,
    last_ms: Option<f32>,
    clock_ns: i64,
    models: Option<Models>,
    glow: Option<Made<(i32, i32, i32, bool, u32)>>,
    round: Option<Round>,
    drawn: Option<(usize, bool, u32)>,
    /// The cover playing, and the cover read for its colours, with the path it was read from.
    cover: Option<(PathBuf, bool)>,
    reading: Option<(PathBuf, Reading)>,
    reading_asked: Option<PathBuf>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn motion_name(at: usize) -> &'static str {
    data().motions.get(at).map_or("none", String::as_str)
}

/// The player's hearing, for the window to take what is heard from (playing.rs, once the player
/// is started).
pub fn hear_from(hearing: Hearing) {
    STATE.with(|state| state.borrow_mut().hearing = Some(hearing));
}

/// The cover of the song playing, as the player shows it large (playing.rs): read for its colours
/// only where the choice is drawn in them.
pub fn cover_is(window: &AppWindow, path: PathBuf, sleeve: bool) {
    STATE.with(|state| state.borrow_mut().cover = Some((path, sleeve)));
    read_cover(window);
}

/// Whether [motion] is drawn in the cover's colours: every one but none (the phone's useCoverMain
/// and useCoverStops: every motion in the one colour). Only the oscilloscope, a breath
/// and the clouds asked once, and the spectrogram stayed grey for every song.
pub fn wants_colours(motion: &str) -> bool {
    motion != "none"
}

/// The cover read for its colours on a thread of its own, where the choice is drawn in them and
/// it has not been read already.
fn read_cover(window: &AppWindow) {
    let asked = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let wants = wants_colours(motion_name(state.motion));
        let (path, sleeve) = state.cover.clone()?;
        let read = state.reading.as_ref().is_some_and(|(of, _)| *of == path) || state.reading_asked.as_ref() == Some(&path);
        if !wants || read {
            return None;
        }
        state.reading_asked = Some(path.clone());
        Some((path, sleeve))
    });
    let Some((path, sleeve)) = asked else { return };
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let reading = image::open(&path).ok().and_then(|picture| {
            let dominant = crate::recap::cover_colour::dominant_of(&picture, sleeve);
            crate::recap::cover_colour::reading_of(&picture, sleeve).map(|(stops, main)| (stops, main, dominant))
        });
        let _ = slint::invoke_from_event_loop(move || {
            if weak.upgrade().is_some() {
                STATE.with(|state| state.borrow_mut().reading = Some((path, reading)));
            }
        });
    });
}

fn show_words(window: &AppWindow) {
    let w = words();
    let spectrum = window.global::<Spectrum>();
    spectrum.set_title(w.motion.as_str().into());
    spectrum.set_note(w.motion_note.as_str().into());
    let at = STATE.with(|state| state.borrow().motion);
    spectrum.set_chosen_said(w.motions.get(motion_name(at)).cloned().unwrap_or_default().into());
}

/// The choices in a card, each with its line (CoverLookSettings's OptionSheet).
fn ask(window: &AppWindow) {
    let w = words();
    let options: Vec<(String, String)> = data()
        .motions
        .iter()
        .map(|motion| (w.motions.get(motion).cloned().unwrap_or_default(), w.motion_notes.get(motion).cloned().unwrap_or_default()))
        .collect();
    let at = STATE.with(|state| state.borrow().motion);
    let weak = window.as_weak();
    let then = move |chosen| {
        if let Some(window) = weak.upgrade() {
            choose(&window, chosen);
        }
    };
    // Asked from the player's card of settings, a page of it; from Settings, a card.
    if window.global::<crate::Panel>().get_open() {
        crate::menu::choose_in_panel(window, &w.motion, "", &options, at, then);
    } else {
        crate::menu::choose(window, &w.motion, "", &options, at, then);
    }
}

/// [at] chosen, kept as the phone keeps it, and drawn from now on.
fn choose(window: &AppWindow, at: usize) {
    let motions = &data().motions;
    let at = at.min(motions.len() - 1);
    settings::write(&data().key, &motions[at]);
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.motion = at;
        // Begun clean: nothing of the last choice is carried into this one.
        forget(&mut state);
    });
    window.global::<Spectrum>().set_motion(at as i32);
    show_words(window);
    show_drawn(window);
    lay(window);
    read_cover(window);
}

/// Everything shown let go of at once.
fn forget(state: &mut State) {
    state.shown = Shown::default();
    state.waterfall = Waterfall::default();
    state.sparks = Sparks::default();
    state.aurora = Aurora::default();
    state.last_ms = None;
    state.drawn = None;
}

/// The room what stands there leaves for what goes out round it (whether it is drawn at all the
/// window works out: a choice on, not held still, not a tape).
fn show_drawn(window: &AppWindow) {
    let at = STATE.with(|state| state.borrow().motion);
    window.global::<Spectrum>().set_room(data().room_taken.get(motion_name(at)).copied().unwrap_or(0.));
}

/// The choice and its words put in, and what the row and the player ask of it answered.
pub fn connect(window: &AppWindow) {
    let at = chosen();
    let models = Models {
        bars: Rc::new(VecModel::from(vec![SpectrumBar::default(); BANDS])),
        rings: Rc::new(VecModel::from(vec![SpectrumRing::default(); view::MOST_RINGS])),
        sparks: Rc::new(VecModel::from(vec![SpectrumDot::default(); MOST])),
        clouds: Rc::new(VecModel::from(vec![SpectrumCloud::default(); CLOUDS])),
    };
    let spectrum = window.global::<Spectrum>();
    spectrum.set_bars(ModelRc::from(models.bars.clone()));
    spectrum.set_rings(ModelRc::from(models.rings.clone()));
    spectrum.set_sparks(ModelRc::from(models.sparks.clone()));
    spectrum.set_clouds(ModelRc::from(models.clouds.clone()));
    spectrum.set_motion(at as i32);
    let tone = std::env::var_os("JUKEBOX_TONE").is_some();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.motion = at;
        state.models = Some(models);
        state.window = Some(window.as_weak());
        if tone {
            state.tone = Some(Tone { analyzer: crate::audio::spectrum::Analyzer::new(TONE_RATE), frame: 0, heard: None });
        }
    });
    show_words(window);
    show_drawn(window);
    // For a picture, the made-up music heard for four seconds before it is taken (the window
    // draws no frames on the desktop pictures are drawn on).
    if tone {
        let weak = window.as_weak();
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(1000), move || {
            if let Some(window) = weak.upgrade() {
                heard_for(&window, 4.);
            }
        });
        PICTURE.with(|picture| *picture.borrow_mut() = Some(timer));
    }

    let weak = window.as_weak();
    spectrum.on_ask(move || {
        if let Some(window) = weak.upgrade() {
            ask(&window);
        }
    });
    let weak = window.as_weak();
    spectrum.on_want(move |wanted, open| {
        if let Some(window) = weak.upgrade() {
            want(&window, wanted, open);
        }
    });
    spectrum.on_placed(|place| STATE.with(|state| state.borrow_mut().place = Some(place)));
    let weak = window.as_weak();
    spectrum.on_frame(move |ms| {
        if let Some(window) = weak.upgrade() {
            frame(&window, ms);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show_words(&window);
        }
    });
}

/// The player as it now is: whether what moves with the music is wanted (a choice on, open,
/// playing, not held still, not a tape) and whether the player is open. Wanted, the samples are
/// looked at and frames asked for; not, what is shown dies down and then nothing is done; closed,
/// it is all let go of.
fn want(window: &AppWindow, wanted: bool, open: bool) {
    let still = window.global::<Motion>().get_still();
    let wanted = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.asked = (wanted, open);
        // The made-up music of pictures plays whether the player does or not; nothing is wanted
        // of a window put away into the tray.
        let wanted = if state.tone.is_some() { state.motion != 0 && open && !still } else { wanted } && !state.away;
        state.wanted = wanted;
        state.watching = wanted;
        state.open = open;
        if let Some(hearing) = state.hearing.as_mut() {
            hearing.watch(wanted);
        }
        if !open || still || state.away {
            forget(&mut state);
        }
        wanted
    });
    lay(window);
    let away = STATE.with(|state| state.borrow().away);
    window.global::<Spectrum>().set_going(!away && (wanted || STATE.with(|state| showing(&state.borrow()))));
    if wanted {
        read_cover(window);
    }
}

/// The window put away into the tray (src/tray): the music plays on, and nothing of this is
/// looked at, worked out or drawn, as the phone's view stops with the screen off.
pub fn put_away() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.away = true;
        state.window.as_ref().and_then(slint::Weak::upgrade)
    });
    if let Some(window) = window {
        let (wanted, open) = STATE.with(|state| state.borrow().asked);
        want(&window, wanted, open);
    }
}

/// The window back from the tray: as the player is now.
pub fn shown_again() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.away = false;
        state.window.as_ref().and_then(slint::Weak::upgrade)
    });
    if let Some(window) = window {
        let (wanted, open) = STATE.with(|state| state.borrow().asked);
        want(&window, wanted, open);
    }
}

/// Anything still to be seen (SpectrumView's `showing`).
fn showing(state: &State) -> bool {
    state.shown.showing()
        || match motion_name(state.motion) {
            "spectrogram" => state.shown.presence > 0. && state.waterfall.showing(),
            "sparks" => state.sparks.showing(),
            "aurora" => state.aurora.showing(),
            _ => false,
        }
}

/// A frame at [ms] of the window's clock: what is heard now taken in, and what is shown laid
/// down. Sixty a second at most.
fn frame(window: &AppWindow, ms: f32) {
    let going = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let seconds = match state.last_ms {
            Some(last) if ms >= last => {
                if f64::from(ms - last) * 1e6 < MIN_FRAME_NS as f64 {
                    return None;
                }
                ((ms - last) / 1000.).min(0.1)
            }
            _ => 1. / 60.,
        };
        state.last_ms = Some(ms);
        step(&mut state, seconds);
        Some(state.watching || showing(&state))
    });
    let Some(going) = going else { return };
    lay(window);
    window.global::<Spectrum>().set_going(going);
}

/// What is shown, a step on by [seconds] toward what is heard now (SpectrumView's doFrame).
fn step(state: &mut State, seconds: f32) {
    state.clock_ns += (f64::from(seconds) * 1e9) as i64;
    let mut heard = Heard::default();
    let live = state.watching
        && match (state.tone.as_mut(), state.hearing.as_mut()) {
            (Some(tone), _) => tone.hear(seconds, &mut heard),
            (None, Some(hearing)) => hearing.heard_now(&mut heard),
            _ => false,
        };
    if !live {
        heard = Heard::default();
    }
    state.heard = heard;
    state.shown.settle(&heard, seconds);
    let motion = motion_name(state.motion);
    let beat = if live && matches!(motion, "ripple" | "punch" | "sparks") { state.shown.listen(&heard, state.clock_ns, motion == "ripple") } else { 0. };
    match motion {
        "punch" => state.shown.punch(beat, seconds),
        "spectrogram" => {
            state.shown.present(state.watching, seconds);
            // Held still while it goes, and begun again clean the next time.
            if state.watching {
                state.waterfall.settle(&state.shown.shown, seconds);
            } else if state.shown.presence == 0. {
                state.waterfall.clear();
            }
        }
        "sparks" => {
            let (shape, round) = stage_shape(state);
            let bright = bright_of(&state.shown.shown);
            state.sparks.settle(seconds, beat, bright, shape, round);
        }
        "aurora" => state.aurora.settle(&state.shown.shown, seconds),
        _ => {}
    }
    state.shown.let_rings_go(state.clock_ns);
    if motion == "breathe" {
        state.shown.breathe(&heard, seconds);
    }
}

/// Where the cover is within the player, for the sparks, the clouds and the glow: a cassette
/// where the cassette itself is, narrower than its square; and whether it is round, a record.
fn stage_shape(state: &State) -> (Shape, bool) {
    let Some(place) = state.place.as_ref() else { return (Shape::default(), false) };
    let inset = if place.face == 2 { place.size * data().numbers.cassette_inset } else { 0. };
    let shape = Shape { left: place.x, top: place.y + inset, right: place.x + place.size, bottom: place.y + place.size - inset };
    (shape, place.face == 1)
}

/// A colour of the theme's as `#rrggbb`, for the phone's colour arithmetic.
fn hex(colour: slint::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", colour.red(), colour.green(), colour.blue())
}

fn colour_of(hex: &str) -> slint::Color {
    let [r, g, b, a] = crate::colour::rgba(hex);
    slint::Color::from_argb_u8(a, r, g, b)
}

/// The row [at] of [model] made [value], only where it is not already.
fn put<T: Clone + PartialEq + 'static>(model: &VecModel<T>, at: usize, value: T) {
    if model.row_data(at).as_ref() != Some(&value) {
        model.set_row_data(at, value);
    }
}

/// Everything laid where it is shown now (SpectrumView's onDraw, for what stands there and for
/// the size of the player).
fn lay(window: &AppWindow) {
    let spectrum = window.global::<Spectrum>();
    let theme = window.global::<Theme>();
    let scale = window.window().scale_factor();
    let accent = hex(theme.get_accent());
    let glass = theme.get_glass();
    let page = hex(theme.get_bg());
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let Some(place) = state.place.clone() else { return };
        let Some(models) = state.models.clone() else { return };
        let motion = motion_name(state.motion);
        let face = FACES.get(place.face as usize).copied().unwrap_or("cover");
        let size = place.size;
        let shape = data().shapes.get(motion).and_then(|faces| faces.get(face)).cloned();
        let mode = shape.as_ref().map_or("", |shape| shape.mode.as_str());
        let reading = state.reading.as_ref().filter(|(of, _)| state.cover.as_ref().is_some_and(|(cover, _)| cover == of)).and_then(|(_, reading)| reading.clone());

        // One colour for every motion but the clouds (Spectrum.tsx's motionColourOf):
        // the cover's own, made to stand out from what it is drawn over: the page round
        // it (rings going out, a jump, sparks, a breath's glow) and under a cassette, a record's
        // black, or the cover itself.
        // The colour the cover shows most of, else its leading one, a grey.
        let main = reading.as_ref().map(|(_, main, dominant)| dominant.as_deref().unwrap_or(main.as_str()));
        let on_page = matches!(motion, "sparks" | "breathe") || matches!(mode, "ripple" | "punch") || face == "cassette";
        let ground = if on_page {
            Some(page.clone())
        } else if face == "record" {
            Some(colours::RECORD_BLACK.to_string())
        } else {
            main.map(str::to_string)
        };
        let ink = colours::motion_colour_of(main, ground.as_deref());
        // The spectrogram's scale in it too, from the next column on.
        let [r, g, b, _] = crate::colour::rgba(&ink);
        state.waterfall.tint((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
        // Half seen through over a theme of glass, as everything over it is.
        let strength = if matches!(motion, "spectrum" | "spectrogram") && glass { data().numbers.glass_strength } else { 1. };
        spectrum.set_ink(colour_of(&ink).into());
        spectrum.set_box(size.max(1.));

        // Its shape within its square, cut in where what stands there is narrower.
        let [inset_x, inset_y] = shape.as_ref().and_then(|shape| shape.inset).unwrap_or([0., 0.]);
        let within = Shape { left: size * inset_x, top: size * inset_y, right: size * (1. - inset_x), bottom: size * (1. - inset_y) };
        let corner = match shape.as_ref().and_then(|shape| shape.corner) {
            Some(corner) if corner < 0. => place.corner,
            Some(corner) => corner / SHAPED_AT * size,
            None => 0.,
        };
        let [top, foot] = shape.as_ref().and_then(|shape| shape.room).unwrap_or([0.6, 1.]);
        let [inner, outer] = shape.as_ref().and_then(|shape| shape.ring).unwrap_or([0.46, 0.98]);
        let round = face == "record";
        let half = size / 2.;
        let shown = &state.shown;

        spectrum.set_grow(match motion {
            "punch" => 1. + PUNCH_GROW * shown.punched,
            "breathe" => 1. + GROW * shown.breath,
            _ => 1.,
        });
        spectrum.set_cut(corner > 0. && (mode == "bars" || (mode == "spectrogram" && !round)));
        spectrum.set_cut_corner(corner);

        // Bars up the band they are in, and the dark under them.
        let bars = mode == "bars" && shown.shown.iter().any(|band| *band > 0.);
        let (from, to) = (size * top, size * foot);
        let slot = within.width() / BANDS as f32;
        let wide = slot * 0.62;
        for (band, value) in shown.shown.iter().enumerate() {
            let tall = if bars { value * (to - from) } else { 0. };
            let bar = if tall < 1. {
                SpectrumBar::default()
            } else {
                let left = within.left + band as f32 * slot + (slot - wide) / 2.;
                SpectrumBar { x: left, y: to - tall, width: wide, height: tall }
            };
            put(&models.bars, band, bar);
        }
        let shaded = bars && shape.as_ref().and_then(|shape| shape.shade).unwrap_or(false);
        let loudness = shown.shown.iter().sum::<f32>() / BANDS as f32;
        spectrum.set_shade(SpectrumArea {
            x: within.left,
            y: from,
            width: within.width(),
            height: to - from,
            alpha: if shaded { ((255. * (loudness * 2.2).min(1.)) as i32) as f32 / 255. } else { 0. },
        });
        spectrum.set_shade_fill(slint::Brush::LinearGradient(i_slint_core::graphics::LinearGradientBrush::new(
            180.,
            [
                i_slint_core::graphics::GradientStop { color: slint::Color::from_argb_u8(0, 0, 0, 0), position: 0. },
                i_slint_core::graphics::GradientStop { color: slint::Color::from_argb_u8(SHADE_DARK, 0, 0, 0), position: 1. },
            ],
        )));

        // Spokes round the label: the low pitches at the top, round to the high at the foot, the
        // same down either side.
        let mut strokes = String::new();
        if mode == "ring" {
            let (from, reach) = (half * inner, half * (outer - inner));
            let spokes = BANDS * 2;
            for place_at in 0..spokes {
                let band = if place_at < BANDS { place_at } else { spokes - 1 - place_at };
                let long = shown.shown[band] * reach;
                if long < 1. {
                    continue;
                }
                let angle = (-std::f64::consts::FRAC_PI_2 + (place_at as f64 + 0.5) * 2. * std::f64::consts::PI / spokes as f64) as f32;
                let (dx, dy) = (f64::from(angle).cos() as f32, f64::from(angle).sin() as f32);
                strokes += &format!("M {:.2} {:.2} L {:.2} {:.2} ", half + dx * from, half + dy * from, half + dx * (from + long), half + dy * (from + long));
            }
            spectrum.set_stroke_width((2. * std::f32::consts::PI * from / spokes as f32 * 0.4).max(1.5));
        }
        spectrum.set_strokes(strokes.into());

        // The line of the sound, across or round the label.
        let mut line = String::new();
        if mode == "scope" && shown.loud > 0. {
            if round {
                let (middle, swing) = (half * (inner + outer) / 2., half * (outer - inner) / 2.);
                let closed = shown.closed();
                for point in 0..=WAVE {
                    let r = middle + swung(closed[point % WAVE]) * swing;
                    let angle = -std::f64::consts::FRAC_PI_2 + 2. * std::f64::consts::PI * point as f64 / WAVE as f64;
                    let (x, y) = (half + angle.cos() as f32 * r, half + angle.sin() as f32 * r);
                    line += &format!("{} {:.2} {:.2} ", if point == 0 { "M" } else { "L" }, x, y);
                }
            } else {
                let (middle, swing) = (size * (top + foot) / 2., size * (foot - top) / 2.);
                for (point, sample) in shown.line.iter().enumerate() {
                    let x = within.left + LINE_EDGE + (within.width() - LINE_EDGE * 2.) * point as f32 / (WAVE - 1) as f32;
                    let y = middle - swung(*sample) * swing;
                    line += &format!("{} {:.2} {:.2} ", if point == 0 { "M" } else { "L" }, x, y);
                }
            }
        }
        spectrum.set_line(line.into());
        // Fading as the music does, down to nothing.
        let fade = (shown.loud * 5.).min(1.);
        spectrum.set_line_width(LINE_WIDTH);
        spectrum.set_under_width(UNDER_WIDTH);
        spectrum.set_under(slint::Color::from_argb_u8(255, 0, 0, 0).into());
        spectrum.set_under_alpha(((UNDER_ALPHA * fade) as i32) as f32 / 255.);
        spectrum.set_ink_alpha(match mode {
            "bars" => ((BAR_ALPHA * strength) as i32) as f32 / 255.,
            "ring" => ((SPOKE_ALPHA * strength) as i32) as f32 / 255.,
            "scope" => ((LINE_ALPHA * fade) as i32) as f32 / 255.,
            _ => 1.,
        });

        // Rings going out from the edge, fast off it and slowing, as a ripple does.
        let line_width = RING_LINE_DP;
        for at in 0..view::MOST_RINGS {
            let ring = match shown.rings.get(at).filter(|_| mode == "ripple") {
                None => SpectrumRing::default(),
                Some(went) => {
                    let gone = ((state.clock_ns - went) as f32 / RING_NS as f32).clamp(0., 1.);
                    let out = RING_REACH_DP * (1. - (1. - gone) * (1. - gone));
                    let alpha = ((200. * (1. - gone)) as i32) as f32 / 255.;
                    if round {
                        let across = within.width() + out * 2. + line_width;
                        SpectrumRing { x: within.left - out - line_width / 2., y: within.top - out - line_width / 2., width: across, height: within.height() + out * 2. + line_width, radius: across / 2., border: line_width, scale_x: 1., scale_y: 1., alpha }
                    } else {
                        // The ring's picture, stretched to stand that far out on every side.
                        SpectrumRing {
                            x: within.left - line_width / 2.,
                            y: within.top - line_width / 2.,
                            width: within.width() + line_width,
                            height: within.height() + line_width,
                            radius: corner + line_width / 2.,
                            border: line_width,
                            scale_x: (within.width() + out * 2.) / within.width(),
                            scale_y: (within.height() + out * 2.) / within.height(),
                            alpha,
                        }
                    }
                }
            };
            put(&models.rings, at, ring);
        }

        // The spectrum as it has gone: along the foot, or round the label.
        lay_waterfall(&spectrum, state, mode, round, size, half * inner, half * outer, (size * top, size * foot), within, strength, scale);

        // The size of the player: sparks, clouds, a breath's glow.
        let (stage, stage_round) = stage_shape(state);
        let sparks = motion == "sparks";
        let dots: Vec<extras::Dot> = if sparks { state.sparks.dots().collect() } else { Vec::new() };
        for at in 0..MOST {
            let dot = dots.get(at).copied();
            put(&models.sparks, at, dot.map_or(SpectrumDot::default(), |dot| SpectrumDot { x: dot.x, y: dot.y, radius: dot.radius, alpha: dot.alpha }));
        }
        let stops: Option<Vec<String>> = reading.as_ref().map(|(stops, ..)| stops.to_vec());
        let cloud_colours: Vec<String> = stops.clone().unwrap_or_else(|| vec![accent.clone()]);
        let clouds = state.aurora.clouds(stage);
        for (at, cloud) in clouds.iter().enumerate() {
            let shown = cloud.filter(|_| motion == "aurora").map_or(SpectrumCloud::default(), |dot| {
                let colour = colour_of(&cloud_colours[at % cloud_colours.len()]);
                SpectrumCloud { x: dot.x, y: dot.y, radius: dot.radius, alpha: dot.alpha, fill: cloud_fill(colour) }
            });
            put(&models.clouds, at, shown);
        }
        let glow = if motion == "breathe" && state.shown.breath > 0. && stage.width() > 0. {
            glow_picture(state, stage, place.corner, stage_round, &ink, scale)
        } else {
            SpectrumPicture::default()
        };
        spectrum.set_glow(glow);
    });
}

/// A cloud's fill, its colour at its middle and none at its edge: Slint's circle reaches its
/// farthest corner, a radius and a half of the square's across, so its stops end at a seventh
/// short of the half-diagonal.
fn cloud_fill(colour: slint::Color) -> slint::Brush {
    slint::Brush::RadialGradient(i_slint_core::graphics::RadialGradientBrush::new_circle([
        i_slint_core::graphics::GradientStop { color: colour, position: 0. },
        i_slint_core::graphics::GradientStop { color: colour.with_alpha(0.), position: std::f32::consts::FRAC_1_SQRT_2 },
    ]))
}

/// The waterfall's picture laid along the foot of what stands there ([room] from top to foot,
/// across [within]) or round the label between [inner] and [outer], made again only when it has
/// moved on a step; and its needle round a record.
#[allow(clippy::too_many_arguments)]
fn lay_waterfall(spectrum: &Spectrum, state: &mut State, mode: &str, round: bool, size: f32, inner: f32, outer: f32, room: (f32, f32), within: Shape, strength: f32, scale: f32) {
    let shown = mode == "spectrogram" && state.waterfall.showing();
    let strength = strength * eased(state.shown.presence);
    if !shown {
        spectrum.set_waterfall(SpectrumPicture::default());
        spectrum.set_needle(SharedString::new());
        state.drawn = None;
        return;
    }
    let alpha = ((255. * strength) as i32) as f32 / 255.;
    let side = (outer * 2. * scale).ceil() as u32;
    let key = (state.waterfall.next(), round, if round { side } else { 0 });
    let fresh = state.drawn != Some(key);
    state.drawn = Some(key);
    let mut picture = spectrum.get_waterfall();
    if round {
        if fresh {
            if !state.round.as_ref().is_some_and(|made| made.fits(side, inner * scale, outer * scale)) {
                state.round = Some(Round::new(side, inner * scale, outer * scale));
            }
            if let Some(made) = state.round.as_ref() {
                let pixels = made.draw(&state.waterfall.ordered(true));
                picture.image = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, made.side(), made.side()));
            }
        }
        let half = size / 2.;
        picture.x = half - outer;
        picture.y = half - outer;
        picture.width = outer * 2.;
        picture.height = outer * 2.;
        // The needle: a fine line across the ring at the top, where what is heard is written.
        spectrum.set_needle(format!("M {half:.2} {:.2} L {half:.2} {:.2}", half - inner, half - outer).into());
        spectrum.set_needle_width(((outer - inner) * 0.03).max(1.5));
        spectrum.set_needle_alpha(((NEEDLE_ALPHA * strength) as i32) as f32 / 255.);
        spectrum.set_needle_ink(slint::Color::from_argb_u8(255, 255, 255, 255).into());
    } else {
        if fresh {
            let pixels = extras::rgba(&state.waterfall.ordered(false));
            picture.image = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, extras::COLUMNS as u32, BANDS as u32));
        }
        picture.x = within.left;
        picture.y = room.0;
        picture.width = within.width();
        picture.height = room.1 - room.0;
        spectrum.set_needle(SharedString::new());
    }
    spectrum.set_blocky(!round);
    picture.alpha = alpha;
    picture.scale = 1.;
    spectrum.set_waterfall(picture);
}

/// A breath's glow behind [shape]: the shape a little larger, blurred, as bright as it will be,
/// made once as the phone makes it (a picture with Android's BlurMaskFilter, Skia's) and laid
/// down as bright as the breath and larger with it; made again where the shape, its corner or
/// its colour changes.
fn glow_picture(state: &mut State, shape: Shape, corner: f32, round: bool, colour: &str, scale: f32) -> SpectrumPicture {
    let blur = GLOW_DP;
    let pad = blur * 2.;
    let rgba = crate::colour::rgba(colour);
    let key = ((shape.width() * scale) as i32, (shape.height() * scale) as i32, (corner * scale) as i32, round, u32::from_be_bytes(rgba));
    if !state.glow.as_ref().is_some_and(|made| made.key == key) {
        let (wide, tall) = ((shape.width() + pad * 2.) * scale, (shape.height() + pad * 2.) * scale);
        if let Some(pixels) = glow_pixels(wide.ceil() as u32, tall.ceil() as u32, pad * scale, blur * scale, corner * scale, round, rgba) {
            let image = Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, wide.ceil() as u32, tall.ceil() as u32));
            state.glow = Some(Made { key, image });
        }
    }
    let Some(made) = state.glow.as_ref() else { return SpectrumPicture::default() };
    let breath = state.shown.breath;
    SpectrumPicture {
        image: made.image.clone(),
        x: shape.left - pad,
        y: shape.top - pad,
        width: shape.width() + pad * 2.,
        height: shape.height() + pad * 2.,
        // None at all between breaths, all of it at the top of one, and larger with it.
        alpha: ((255. * breath) as i32).clamp(0, 255) as f32 / 255.,
        scale: 1. + GLOW_GROW * breath,
    }
}

/// The glow's picture, [wide] by [tall] pixels, the shape [pad] in from its edges: RGBA, its
/// alpha premultiplied.
fn glow_pixels(wide: u32, tall: u32, pad: f32, blur: f32, corner: f32, round: bool, [r, g, b, _]: [u8; 4]) -> Option<Vec<u8>> {
    let mut surface = skia_safe::surfaces::raster_n32_premul((wide as i32, tall as i32))?;
    let canvas = surface.canvas();
    canvas.clear(skia_safe::Color::TRANSPARENT);
    let mut paint = skia_safe::Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(skia_safe::Color::from_argb(255, r, g, b));
    paint.set_mask_filter(crate::recap::draw::paint::blur_of(blur));
    let out = blur * 0.45;
    let rect = skia_safe::Rect::from_ltrb(pad - out, pad - out, wide as f32 - pad + out, tall as f32 - pad + out);
    if round {
        canvas.draw_oval(rect, &paint);
    } else {
        canvas.draw_round_rect(rect, corner + out, corner + out, &paint);
    }
    let info = skia_safe::ImageInfo::new((wide as i32, tall as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Premul, None);
    let mut pixels = vec![0u8; (wide * tall * 4) as usize];
    surface.read_pixels(&info, &mut pixels, (wide * 4) as usize, (0, 0)).then_some(pixels)
}

/// For pictures (JUKEBOX_TONE=1): the made-up music heard for [seconds] at sixty frames a second,
/// laid down at once, since a window on another desktop draws no frames to step it by.
pub fn heard_for(window: &AppWindow, seconds: f32) {
    let frames = (seconds * 60.) as usize;
    let going = STATE.with(|state| {
        let mut state = state.borrow_mut();
        for _ in 0..frames {
            step(&mut state, 1. / 60.);
        }
        state.watching || showing(&state)
    });
    lay(window);
    window.global::<Spectrum>().set_going(going);
}

thread_local! {
    static PICTURE: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

#[cfg(test)]
mod tests;

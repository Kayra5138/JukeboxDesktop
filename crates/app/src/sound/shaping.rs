//! Settings › Sound's shaping of the music: the Sound page's rows to the Equalizer and the
//! Effects and its switch for evening out loudness, and the two pages (the phone's
//! EqualizerPage.tsx, BandEditor.tsx, ResponseCurve.tsx and EffectsPage.tsx, with their rules
//! from equalizer/bands.ts, presets.ts and player/effects.ts). The words are the phone's (the
//! words' `shaping`, src/words), and so are the answers the tests hold the rounding and writing
//! of every figure to, in every language (data/shaping.json). A change reaches the player at once (publish) and is
//! kept where the phone keeps it as a slider is let go (shaping.rs, places.rs).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use serde::Deserialize;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::nudge;
use crate::audio::effects::{self, Effects};
use crate::audio::autoeq;
use crate::audio::equalizer::{self, Band, Kind, MAX_BANDS, Parametric, Preset};
use crate::audio::presets::{self, Naming};
use crate::audio::music_speed::{MusicSpeed, PLAY_PRESETS, PlayPreset};
use crate::audio::{loudness, shaping};
use crate::{AppWindow, BandLine, CurveDot, CurveName, CurveRule, EffectChip, Panel, Shaping, ShapingWords, places, playing};

#[cfg(test)]
const SHAPING: &str = include_str!("../../../../data/shaping.json");

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    equalizer: String,
    equalizer_note: String,
    effects: String,
    effects_note: String,
    loudness: String,
    loudness_note: String,
    eq_title: String,
    attached: String,
    saved: String,
    presets: String,
    bands: String,
    no_bands: String,
    add_band: String,
    full: String,
    preamp: String,
    automatic: String,
    by_hand: String,
    nothing_boosted: String,
    turned_down: String,
    clips_above: String,
    low_enough: String,
    reset_all: String,
    confirm_delete: String,
    delete: String,
    built_in: BTreeMap<String, String>,
    types: BTreeMap<String, String>,
    frequency: String,
    gain: String,
    width_q: String,
    corner_q: String,
    peak_hint: String,
    shelf_hint: String,
    remove_this: String,
    band_said: String,
    fx_title: String,
    fx_presets: BTreeMap<String, Named>,
    voices: BTreeMap<String, Named>,
    own_settings: String,
    how_much: String,
    voice_note: String,
    stereo: String,
    width: String,
    mono: String,
    as_recorded: String,
    balance: String,
    centre: String,
    left: String,
    right: String,
    swap: String,
    swap_note: String,
    room: String,
    reverb: String,
    reverb_note: String,
    headphones: String,
    crossfeed: String,
    crossfeed_note: String,
    rotation: String,
    depth: String,
    turn_takes: String,
    seconds: String,
    rotation_note: String,
    level: String,
    fx_preamp: String,
    level_note: String,
    off: String,
    save_as: String,
    rename_as: String,
    import_auto_eq: String,
    kept_as: String,
    renamed_to: String,
    keep_curve_as: String,
    keep_correction_as: String,
    name_placeholder: String,
    keep: String,
    a_name: String,
    rename: String,
    save: String,
    cancel: String,
    import: String,
    file_unreadable: String,
    my_curve: String,
    pub auto_eq: autoeq::Said,
}

#[derive(Deserialize, Clone)]
pub struct Named {
    name: String,
    hint: String,
}

/// The shaping's words in the language in use.
pub fn words() -> Words {
    (*crate::words::part::<Words>("shaping")).clone()
}

impl Words {
    fn kind(&self, kind: Kind) -> String {
        self.types.get(kind.key()).cloned().unwrap_or_default()
    }

    fn shown(&self) -> ShapingWords {
        let s = |text: &String| SharedString::from(text.as_str());
        ShapingWords {
            equalizer: s(&self.equalizer),
            equalizer_note: s(&self.equalizer_note),
            effects: s(&self.effects),
            effects_note: s(&self.effects_note),
            loudness: s(&self.loudness),
            loudness_note: s(&self.loudness_note),
            eq_title: s(&self.eq_title),
            attached: s(&self.attached),
            saved: s(&self.saved),
            presets: s(&self.presets),
            bands: s(&self.bands),
            no_bands: s(&self.no_bands),
            add_band: s(&self.add_band),
            full: s(&self.full),
            preamp: s(&self.preamp),
            automatic: s(&self.automatic),
            by_hand: s(&self.by_hand),
            reset_all: s(&self.reset_all),
            types: ModelRc::new(VecModel::from(Kind::ALL.iter().map(|k| SharedString::from(self.kind(*k))).collect::<Vec<_>>())),
            frequency: s(&self.frequency),
            gain: s(&self.gain),
            width_q: s(&self.width_q),
            corner_q: s(&self.corner_q),
            peak_hint: s(&self.peak_hint),
            shelf_hint: s(&self.shelf_hint),
            remove_this: s(&self.remove_this),
            fx_title: s(&self.fx_title),
            how_much: s(&self.how_much),
            voice_note: s(&self.voice_note),
            stereo: s(&self.stereo),
            width: s(&self.width),
            balance: s(&self.balance),
            swap: s(&self.swap),
            swap_note: s(&self.swap_note),
            room: s(&self.room),
            reverb: s(&self.reverb),
            reverb_note: s(&self.reverb_note),
            headphones: s(&self.headphones),
            crossfeed: s(&self.crossfeed),
            crossfeed_note: s(&self.crossfeed_note),
            rotation: s(&self.rotation),
            depth: s(&self.depth),
            turn_takes: s(&self.turn_takes),
            rotation_note: s(&self.rotation_note),
            level: s(&self.level),
            fx_preamp: s(&self.fx_preamp),
            level_note: s(&self.level_note),
            save_as: s(&self.save_as),
            rename_as: s(&self.rename_as),
            import_auto_eq: s(&self.import_auto_eq),
            auto_eq_about: s(&self.auto_eq.about),
            auto_eq_text: s(&self.auto_eq.text_label),
            choose_file: s(&self.auto_eq.choose_file),
            cancel: s(&self.cancel),
            import: s(&self.import),
        }
    }

    fn naming(&self) -> Naming<'_> {
        Naming { my_curve: &self.my_curve, built_in: &self.built_in }
    }

    /// The words of [page], for Settings' search.
    pub fn of_page(&self, page: &str) -> Vec<String> {
        let texts: Vec<&String> = match page {
            "settings-sound" => vec![&self.equalizer, &self.equalizer_note, &self.effects, &self.effects_note, &self.loudness, &self.loudness_note],
            "equalizer" => vec![
                &self.eq_title, &self.presets, &self.save_as, &self.import_auto_eq, &self.bands, &self.add_band, &self.preamp,
                &self.automatic, &self.by_hand, &self.reset_all,
            ],
            "autoeq" => vec![&self.auto_eq.about],
            "effects" => vec![
                &self.fx_title, &self.stereo, &self.width, &self.balance, &self.swap, &self.swap_note, &self.room, &self.reverb,
                &self.reverb_note, &self.headphones, &self.crossfeed, &self.crossfeed_note, &self.rotation, &self.rotation_note,
                &self.level, &self.fx_preamp, &self.level_note,
            ],
            _ => vec![],
        };
        texts.into_iter().cloned().collect()
    }
}

/// JavaScript's Math.round: halves up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The language in use's decimal (format.decimal).
fn decimal(value: f64, places: usize) -> String {
    crate::words::format::decimal(value, places)
}

/// A figure to at most [places] decimals and no more of them than it needs, as the language
/// writes a decimal (bands.ts shortest: noughts after the mark taken off, then a lone mark).
fn shortest(value: f64, places: usize) -> String {
    if places == 0 {
        return format!("{}", js_round(value));
    }
    let written = decimal(value, places);
    let trimmed = if written.contains(['.', ',']) { written.trim_end_matches('0') } else { &written };
    trimmed.trim_end_matches(['.', ',']).to_string()
}

/// `105 Hz`, `1.45 kHz`, `10 kHz` (formatHz).
pub fn format_hz(hz: f64) -> String {
    if hz < 1_000. {
        return format!("{} Hz", shortest(hz, if hz < 100. { 1 } else { 0 }));
    }
    format!("{} kHz", shortest(hz / 1_000., 2))
}

/// `+5.5 dB`, `−3.4 dB`, `0 dB`, with a real minus (formatDb).
pub fn format_db(db: f64) -> String {
    let rounded: f64 = crate::words::format::of(0).decimal(db, 1).parse().unwrap_or(0.);
    if rounded == 0. {
        return "0 dB".into();
    }
    format!("{}{} dB", if rounded > 0. { "+" } else { "−" }, shortest(rounded.abs(), 1))
}

pub fn format_q(q: f64) -> String {
    shortest(q, 2)
}

/// How many decibels either side of nought the curve is drawn to: twelve, or the next six up
/// that holds it (curveSpan).
pub fn curve_span(points: &[f64]) -> f64 {
    let furthest = points.iter().fold(0f64, |most, p| most.max(p.abs()));
    12f64.max((furthest / 6. - 1e-9).ceil() * 6.)
}

/// How many points the curve is worked out at, and the frequencies that get a line down it and
/// those that get a name (ResponseCurve.tsx).
const POINTS: usize = 81;
const MARKS: [f64; 8] = [50., 100., 200., 500., 1_000., 2_000., 5_000., 10_000.];
const NAMED: [(f64, &str); 3] = [(100., "100"), (1_000., "1k"), (10_000., "10k")];

/// A slider of the pages: its ends, its steps and its words, by its kind.
fn ends(kind: &str) -> (f64, f64) {
    match kind {
        "hz" => (0., 1.),
        "gain" => (-20., 20.),
        "q" => (-1., 1.),
        "preamp" => (-20., 12.),
        "width" => (0., 2.),
        "balance" => (-1., 1.),
        "seconds" => (2., 40.),
        "fx-preamp" => (-12., 6.),
        _ => (0., 1.),
    }
}

fn snap(kind: &str, value: f64) -> f64 {
    match kind {
        "hz" => equalizer::position_of_hz(equalizer::rounded_hz(equalizer::hz_at(value))),
        "q" => equalizer::rounded_q(10f64.powf(value)).log10(),
        "gain" | "preamp" | "fx-preamp" => js_round(value * 2.) / 2.,
        "seconds" => js_round(value),
        _ => js_round(value * 20.) / 20.,
    }
}

fn format(words: &Words, kind: &str, value: f64) -> String {
    let percent = |v: f64| crate::words::format::percent(js_round(v * 100.));
    match kind {
        "hz" => format_hz(equalizer::hz_at(value)),
        "gain" | "preamp" => format_db(value),
        "q" => format_q(10f64.powf(value)),
        "mix" => percent(value),
        "width" if value == 0. => words.mono.clone(),
        "width" if value == 1. => words.as_recorded.clone(),
        "width" => percent(value),
        "balance" => {
            let by = js_round(value * 100.).abs().to_string();
            if value == 0. {
                words.centre.clone()
            } else if value < 0. {
                words.left.replace("{percent}", &by)
            } else {
                words.right.replace("{percent}", &by)
            }
        }
        "seconds" => words.seconds.replace("{count}", &js_round(value).to_string()),
        "fx-preamp" => format!("{}{} dB", if value > 0. { "+" } else { "" }, decimal(value, 1)),
        _ if value == 0. => words.off.clone(),
        _ => percent(value),
    }
}

/// What the pages show and change: the equalizer's switch and tone, its bands, the effects, the
/// delete waiting for its second press, and where each is kept.
struct State {
    words: Words,
    tone: shaping::Tone,
    parametric: Parametric,
    effects: Effects,
    /// The music's speed and pitch (Nightcore, Slowed), and whether a tape plays, which has
    /// neither offered.
    music: MusicSpeed,
    tape: bool,
    armed: bool,
    /// What the last thing done to the curves kept came to, where it needs saying (the phone's
    /// `note`): a name other than the one typed, or what a correction brought in.
    said: String,
    /// The correction being brought in: whether its page is in the player's card, and why the
    /// last text could not be read.
    import_in_card: bool,
    import_problem: String,
    equalizer_at: PathBuf,
    effects_at: PathBuf,
    loudness_at: PathBuf,
    music_at: PathBuf,
    bands: Rc<VecModel<BandLine>>,
}

impl State {
    fn presets(&self) -> Vec<Preset> {
        equalizer::built_in().into_iter().chain(self.parametric.presets.iter().cloned()).collect()
    }

    fn label_of(&self, name: &str) -> String {
        self.words.naming().label_of(name)
    }

    fn current(&self) -> Option<String> {
        let presets = self.presets();
        equalizer::matching(&self.parametric.bands, self.parametric.preamp_db, &presets).map(str::to_owned)
    }

    /// The curve in force for the player, now.
    fn publish(&self) {
        equalizer::publish(self.parametric.curve(self.tone.enabled));
    }

    fn keep_equalizer(&self) {
        if let Err(error) = shaping::write_equalizer(&self.equalizer_at, self.tone, Some(&self.parametric)) {
            eprintln!("the equalizer could not be kept: {error}");
        }
    }

    /// The music's speed and pitch kept, and the player told.
    fn keep_music(&self) {
        if let Err(error) = self.music.write(&self.music_at) {
            eprintln!("the music's speed could not be kept: {error}");
        }
        playing::music_speed_to(self.music);
    }

    fn keep_effects(&self) {
        if let Err(error) = self.effects.write(&self.effects_at) {
            eprintln!("the effects could not be kept: {error}");
        }
    }

    /// The bands changed: in force at once, kept where [done].
    fn shaped(&mut self, done: bool) {
        self.armed = false;
        self.publish();
        if done {
            self.keep_equalizer();
        }
    }
}

/// The page's lines of the bands, changed in place where there are as many as before, so that
/// a slider being dragged in one is not made again under the pointer.
fn show_bands(state: &State) {
    let lines: Vec<BandLine> = state
        .parametric
        .bands
        .iter()
        .enumerate()
        .map(|(index, band)| {
            let (hz, gain) = (format_hz(band.hz), format_db(band.gain_db));
            let said = state
                .words
                .band_said
                .replace("{band}", &(index + 1).to_string())
                .replace("{type}", &state.words.kind(band.kind))
                .replace("{frequency}", &hz)
                .replace("{gain}", &gain)
                .replace("{q}", &format_q(band.q));
            BandLine {
                kind: Kind::ALL.iter().position(|k| *k == band.kind).unwrap_or(0) as i32,
                kind_name: state.words.kind(band.kind).into(),
                hz: hz.into(),
                gain: gain.into(),
                said: said.into(),
                position: equalizer::position_of_hz(band.hz) as f32,
                gain_db: band.gain_db as f32,
                q_log: band.q.log10() as f32,
            }
        })
        .collect();
    if lines.len() == state.bands.row_count() {
        for (at, line) in lines.into_iter().enumerate() {
            if state.bands.row_data(at).as_ref() != Some(&line) {
                state.bands.set_row_data(at, line);
            }
        }
    } else {
        state.bands.set_vec(lines);
    }
}

fn rules(list: Vec<CurveRule>) -> ModelRc<CurveRule> {
    ModelRc::new(VecModel::from(list))
}

/// The equalizer as its page shows it: the curve drawn, the presets, the bands and the preamp.
fn show_equalizer(shaping: &Shaping, state: &State) {
    let words = &state.words;
    let bands = &state.parametric.bands;
    shaping.set_eq_on(state.tone.enabled);
    shaping.set_attached(playing::is_playing());
    let points = equalizer::response(bands, POINTS);
    let span = curve_span(&points);
    let y = |db: f64| 500. - db / span * 500.;
    let x = |index: usize| index as f64 / (POINTS - 1) as f64 * 1000.;
    let line: Vec<String> = points.iter().enumerate().map(|(i, db)| format!("{:.2} {:.2}", x(i), y(*db))).collect();
    shaping.set_curve_line(format!("M {}", line.join(" L ")).into());
    shaping.set_curve_area(format!("M 0 500 L {} L 1000 500 Z", line.join(" L ")).into());
    shaping.set_span_top(format!("+{span} dB").into());
    shaping.set_span_bottom(format!("−{span}").into());
    let steps = (span / 6.) as i32;
    shaping.set_across(rules((-steps..=steps).map(|step| CurveRule { at: (y(f64::from(step) * 6.) / 1000.) as f32, strong: step == 0 }).collect()));
    shaping.set_down(rules(
        MARKS.iter().map(|hz| CurveRule { at: equalizer::position_of_hz(*hz) as f32, strong: NAMED.iter().any(|(n, _)| n == hz) }).collect(),
    ));
    shaping.set_names(ModelRc::new(VecModel::from(
        NAMED.iter().map(|(hz, name)| CurveName { at: equalizer::position_of_hz(*hz) as f32, name: (*name).into() }).collect::<Vec<_>>(),
    )));
    let dots: Vec<CurveDot> = bands
        .iter()
        .filter(|band| band.gain_db != 0.)
        .map(|band| CurveDot {
            x: equalizer::position_of_hz(band.hz) as f32,
            y: (y(equalizer::gain_db(bands, band.hz, equalizer::REFERENCE_RATE)) / 1000.).clamp(0., 1.) as f32,
        })
        .collect();
    shaping.set_dots(ModelRc::new(VecModel::from(dots)));

    let presets = state.presets();
    let current = state.current();
    shaping.set_presets(ModelRc::new(VecModel::from(presets.iter().map(|p| SharedString::from(state.label_of(&p.name))).collect::<Vec<_>>())));
    shaping.set_preset(current.as_ref().and_then(|name| presets.iter().position(|p| &p.name == name)).map_or(-1, |at| at as i32));
    let mine = current.as_ref().is_some_and(|name| state.parametric.presets.iter().any(|p| &p.name == name));
    shaping.set_preset_mine(mine);
    shaping.set_armed(state.armed);
    let delete = match (&current, state.armed) {
        (Some(name), true) => words.confirm_delete.replace("{name}", name),
        _ => words.delete.clone(),
    };
    shaping.set_delete_label(delete.into());
    shaping.set_said(state.said.as_str().into());
    shaping.set_import_problem(state.import_problem.as_str().into());
    show_bands(state);
    shaping.set_full(bands.len() >= MAX_BANDS);

    let automatic = equalizer::auto_preamp_db(bands, equalizer::REFERENCE_RATE);
    shaping.set_automatic(state.parametric.preamp_db.is_none());
    let note = match state.parametric.preamp_db {
        None if automatic == 0. => words.nothing_boosted.clone(),
        None => words.turned_down.replace("{by}", &format_db(automatic.abs()).replace('+', "")),
        Some(preamp) if preamp > automatic + 0.05 => words.clips_above.replace("{level}", &format_db(automatic)),
        Some(_) => words.low_enough.clone(),
    };
    if let Some(preamp) = state.parametric.preamp_db {
        shaping.set_preamp(preamp as f32);
    }
    shaping.set_preamp_note(note.into());
}

/// One chip of the effects: Off, which speaks for everything, a stereo shape, a way of playing
/// the music otherwise (its speed and pitch, never for a tape), or a treatment of the voice.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fx {
    Off,
    Shape(&'static str),
    Play(&'static PlayPreset),
    Voice(&'static str),
}

impl Fx {
    fn id(self) -> &'static str {
        match self {
            Fx::Off => effects::OFF,
            Fx::Shape(id) | Fx::Voice(id) => id,
            Fx::Play(preset) => preset.id,
        }
    }
}

/// The chips in the page's order (EffectsPage.tsx): Off, the stereo shapes, Nightcore and Slowed
/// unless a tape plays, the voices.
fn fx_chips(tape: bool) -> Vec<Fx> {
    let mut all = vec![Fx::Off];
    all.extend(effects::PRESETS[1..].iter().map(|id| Fx::Shape(id)));
    if !tape {
        all.extend(PLAY_PRESETS.iter().map(Fx::Play));
    }
    all.extend(effects::VOICES[1..].iter().map(|id| Fx::Voice(id)));
    all
}

/// Each chip's words, whether it is on, and whether it is pressed on and off by itself.
fn chips(state: &State) -> Vec<(String, bool, bool)> {
    let fx = &state.effects;
    let shape = fx.shape_preset();
    let playing = state.music.preset().map(|p| p.id);
    let named = |id: &str, from: &BTreeMap<String, Named>| from.get(id).map_or_else(|| id.to_owned(), |n| n.name.clone());
    fx_chips(state.tape)
        .into_iter()
        .map(|chip| match chip {
            Fx::Off => (state.words.off.clone(), fx.blank() && playing.is_none(), false),
            Fx::Shape(id) => (named(id, &state.words.fx_presets), shape == Some(id), false),
            Fx::Play(preset) => (named(preset.id, &state.words.fx_presets), playing == Some(preset.id), true),
            Fx::Voice(id) => (named(id, &state.words.voices), fx.voice == id, true),
        })
        .collect()
}

/// The effects beside the player, in their order there (PlayerSettings' EFFECT_CHIPS), each with
/// whether it is one of the few always shown, the rest behind More.
const QUICK: [(&str, bool); 13] = [
    ("off", true),
    ("mono", true),
    ("nightcore", true),
    ("slowed", true),
    ("vintage", true),
    ("wide", false),
    ("headphones", false),
    ("8d", false),
    ("karaoke", false),
    ("robot", false),
    ("swirl", false),
    ("chipmunk", false),
    ("squeak", false),
];

/// Where the effect [id] stands among the Effects page's chips (`fx_chips`), if it is there.
fn chip_at(id: &str, tape: bool) -> Option<usize> {
    fx_chips(tape).iter().position(|chip| chip.id() == id)
}

/// Whether one of the effects behind More is on: the card opens with them shown, so that what is
/// playing is never under a button.
fn hidden_on(state: &State) -> bool {
    let all = chips(state);
    QUICK.iter().filter(|(_, first)| !first).filter_map(|(id, _)| chip_at(id, state.tape)).any(|at| all[at].1)
}

/// The effects beside the player: every one of them in their order there, those always shown
/// (their first few), each by its place among the page's chips; what the voice on does.
fn show_panel(panel: &Panel, state: &State) {
    let all = chips(state);
    let quick: Vec<(EffectChip, i32, bool)> = QUICK
        .iter()
        .filter_map(|(id, first)| chip_at(id, state.tape).map(|at| (at, *first)))
        .map(|(at, first)| {
            let (label, on, toggles) = all[at].clone();
            (EffectChip { label: label.into(), on, toggles }, at as i32, first)
        })
        .collect();
    let first: Vec<EffectChip> = quick.iter().filter(|(_, _, first)| *first).map(|(chip, _, _)| chip.clone()).collect();
    crate::models::put(panel.get_first_chips(), first, |chips| panel.set_first_chips(chips));
    crate::models::put(panel.get_chip_at(), quick.iter().map(|(_, at, _)| *at).collect(), |at| panel.set_chip_at(at));
    crate::models::put(panel.get_chips(), quick.into_iter().map(|(chip, _, _)| chip).collect(), |chips| panel.set_chips(chips));
    let voice = &state.effects.voice;
    let hint = if voice == effects::OFF { String::new() } else { state.words.voices.get(voice).map(|n| n.hint.clone()).unwrap_or_default() };
    panel.set_voice_hint(hint.into());
}

fn show_effects(shaping: &Shaping, state: &State) {
    let fx = &state.effects;
    let words = &state.words;
    let shown: Vec<EffectChip> = chips(state).into_iter().map(|(label, on, toggles)| EffectChip { label: label.into(), on, toggles }).collect();
    crate::models::put(shaping.get_chips(), shown, |chips| shaping.set_chips(chips));
    let hint = if fx.voice != effects::OFF {
        words.voices.get(&fx.voice).map(|n| n.hint.clone())
    } else if let Some(play) = state.music.preset() {
        words.fx_presets.get(play.id).map(|n| n.hint.clone())
    } else {
        fx.shape_preset().and_then(|id| words.fx_presets.get(id)).map(|n| n.hint.clone())
    };
    shaping.set_chip_hint(hint.unwrap_or_else(|| words.own_settings.clone()).into());
    shaping.set_voiced(fx.voice != effects::OFF);
    shaping.set_voice_mix(fx.voice_mix);
    shaping.set_width(fx.width);
    shaping.set_balance(fx.balance);
    shaping.set_swap(fx.swap);
    shaping.set_reverb(fx.reverb);
    shaping.set_crossfeed(fx.crossfeed);
    shaping.set_rotate(fx.rotate);
    shaping.set_rotate_seconds(fx.rotate_seconds);
    shaping.set_fx_preamp(fx.preamp_db);
}

fn read_into(state: &mut State) {
    let (tone, parametric) = shaping::read_equalizer(&state.equalizer_at);
    state.tone = tone;
    state.parametric = parametric;
    state.effects = Effects::load(&state.effects_at);
    state.music = MusicSpeed::read(&state.music_at);
    state.tape = playing::tape_plays();
    state.armed = false;
}

/// The page a correction is brought in on, under the equalizer's (Settings' tree, the card's).
pub const IMPORT_PAGE: &str = "autoeq";

/// Back from the page a correction is brought in on to the equalizer's, where it was opened.
fn leave_import(window: &AppWindow, in_card: bool) {
    if in_card {
        window.global::<Panel>().invoke_up();
    } else if window.global::<crate::Settings>().get_page() == IMPORT_PAGE {
        window.global::<crate::Settings>().invoke_back();
    }
}

/// Asks for the name to keep the curve in force under, [initial] in the box (TextPrompt), and
/// keeps it so (presets::saved), saying so where the name it got is not the one typed; a
/// correction brought in is asked for as one.
fn ask_to_keep(window: &AppWindow, held: &Rc<RefCell<State>>, shown: &Rc<dyn Fn()>, initial: &str, correction: bool) {
    let words = held.borrow().words.clone();
    let heading = if correction { &words.keep_correction_as } else { &words.keep_curve_as };
    let (held, shown) = (held.clone(), shown.clone());
    crate::menu::prompt(window, heading, &words.name_placeholder, initial, &words.keep, move |text| {
        let mut state = held.borrow_mut();
        let parametric = &state.parametric;
        let (list, name) = presets::saved(&parametric.presets, &text, &parametric.bands, parametric.preamp_db, &state.words.naming());
        state.parametric.presets = list;
        // Only worth saying when it is not the name that was typed.
        state.said = if name == text { String::new() } else { state.words.kept_as.replace("{name}", &name) };
        state.shaped(true);
        drop(state);
        shown();
    });
}

/// [text] read as a correction (audio::autoeq): where it holds none, why is said on the page and
/// the text stays; where it does, the page goes, the curve is in force at once with the file's own
/// preamp or the automatic one, what came of it is said, and a name is asked for, since a
/// correction is the one curve that cannot be made again by hand (EqualizerPage's onImport).
fn bring_in(window: &AppWindow, held: &Rc<RefCell<State>>, shown: &Rc<dyn Fn()>, text: &str, file_name: Option<&str>) {
    let read = autoeq::parse(text);
    let mut state = held.borrow_mut();
    let (ok, message) = autoeq::describe(&read, &state.words.auto_eq, crate::words::now());
    if !ok {
        state.import_problem = message;
        drop(state);
        shown();
        return;
    }
    state.import_problem.clear();
    state.parametric.bands = read.bands;
    state.parametric.preamp_db = presets::held_preamp(read.preamp_db);
    state.said = message;
    state.shaped(true);
    let in_card = state.import_in_card;
    drop(state);
    window.global::<Shaping>().set_open(-1);
    window.global::<crate::Settings>().set_unfolded(false);
    leave_import(window, in_card);
    shown();
    ask_to_keep(window, held, shown, &autoeq::name_from_file(file_name), true);
}

/// Fills the shaping in [window] and answers it, kept at the phone's places beside the database.
pub fn connect(window: &AppWindow) {
    connect_at(window, places::effects(), places::audio_effects(), places::loudness(), places::music_speed());
}

fn connect_at(window: &AppWindow, equalizer_at: PathBuf, effects_at: PathBuf, loudness_at: PathBuf, music_at: PathBuf) {
    let words = words();
    let shaping = window.global::<Shaping>();
    shaping.set_words(words.shown());
    let bands = Rc::new(VecModel::default());
    shaping.set_bands(ModelRc::from(bands.clone()));
    let state = Rc::new(RefCell::new(State {
        words,
        tone: shaping::Tone::default(),
        parametric: Parametric::default(),
        effects: Effects::default(),
        music: MusicSpeed::default(),
        tape: false,
        armed: false,
        said: String::new(),
        import_in_card: false,
        import_problem: String::new(),
        equalizer_at,
        effects_at,
        loudness_at,
        music_at,
        bands,
    }));
    read_into(&mut state.borrow_mut());
    shaping.set_even(loudness::enabled(&state.borrow().loudness_at));

    shaping.on_snap(|kind, value| snap(&kind, f64::from(value)) as f32);
    shaping.on_nudged(|kind, value, by| {
        let (least, most) = ends(&kind);
        nudge(f64::from(value), by, least, most, |v| snap(&kind, v)) as f32
    });
    let held = state.clone();
    shaping.on_format(move |kind, value, _language| format(&held.borrow().words, &kind, f64::from(value)).into());

    // Every change below is answered by showing both pages again from the state.
    let answer: Rc<dyn Fn()> = {
        let weak = window.as_weak();
        let state = state.clone();
        Rc::new(move || {
            let Some(window) = weak.upgrade() else { return };
            let shaping = window.global::<Shaping>();
            let state = state.borrow();
            show_equalizer(&shaping, &state);
            show_effects(&shaping, &state);
            show_panel(&window.global::<Panel>(), &state);
        })
    };
    answer();
    // The player's card of settings opened: the effects behind More shown where one of them is on.
    let weak = window.as_weak();
    let held = state.clone();
    window.global::<Panel>().on_opened(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Panel>().set_more(hidden_on(&held.borrow()));
        }
    });
    // In a language chosen, both pages said again.
    let weak = window.as_weak();
    let held = state.clone();
    let shown = answer.clone();
    crate::words::when_changed(move || {
        held.borrow_mut().words = self::words();
        if let Some(window) = weak.upgrade() {
            window.global::<Shaping>().set_words(held.borrow().words.shown());
        }
        shown();
    });

    let weak = window.as_weak();
    let held = state.clone();
    let shown = answer.clone();
    shaping.on_read(move || {
        read_into(&mut held.borrow_mut());
        if let Some(window) = weak.upgrade() {
            window.global::<Shaping>().set_even(loudness::enabled(&held.borrow().loudness_at));
        }
        shown();
    });
    let held = state.clone();
    shaping.on_switch_even(move |on| {
        if let Err(error) = loudness::write_enabled(&held.borrow().loudness_at, on) {
            eprintln!("evening out loudness could not be kept: {error}");
        }
        playing::loudness_changed(on);
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_switch_eq(move |on| {
        let mut state = held.borrow_mut();
        state.tone.enabled = on;
        state.shaped(true);
        drop(state);
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_choose_preset(move |at| {
        let mut state = held.borrow_mut();
        let Some(preset) = state.presets().into_iter().nth(at.max(0) as usize).filter(|_| state.tone.enabled) else { return };
        state.parametric.bands = preset.bands;
        state.parametric.preamp_db = preset.preamp_db;
        state.said.clear();
        state.shaped(true);
        drop(state);
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_delete_preset(move || {
        let mut state = held.borrow_mut();
        let Some(name) = state.current().filter(|_| state.tone.enabled) else { return };
        if state.armed {
            state.parametric.presets = presets::removed(&state.parametric.presets, &name);
            state.said.clear();
            state.shaped(true);
        } else {
            state.armed = true;
        }
        drop(state);
        shown();
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_save_preset(move || {
        let Some(window) = weak.upgrade() else { return };
        let mut state = held.borrow_mut();
        if !state.tone.enabled {
            return;
        }
        state.armed = false;
        // One of one's own, changed and saved again, most likely wants its own name back.
        let initial = state.current().filter(|name| state.parametric.presets.iter().any(|p| &p.name == name)).unwrap_or_default();
        drop(state);
        shown();
        ask_to_keep(&window, &held, &shown, &initial, false);
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_rename_preset(move || {
        let Some(window) = weak.upgrade() else { return };
        let mut state = held.borrow_mut();
        let Some(from) = state.current().filter(|name| state.tone.enabled && state.parametric.presets.iter().any(|p| &p.name == name)) else {
            return;
        };
        state.armed = false;
        let words = state.words.clone();
        drop(state);
        shown();
        let (held, shown) = (held.clone(), shown.clone());
        let initial = from.clone();
        crate::menu::prompt(&window, &words.rename, &words.a_name, &initial, &words.save, move |text| {
            let mut state = held.borrow_mut();
            let (list, name) = presets::renamed(&state.parametric.presets, &from, &text, &state.words.naming());
            state.parametric.presets = list;
            state.said = if name == text { String::new() } else { state.words.renamed_to.replace("{name}", &name) };
            state.shaped(true);
            drop(state);
            shown();
        });
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_open_import(move |in_card| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = held.borrow_mut();
        state.armed = false;
        state.import_in_card = in_card;
        state.import_problem.clear();
        drop(state);
        // Each time it is opened, a new box, empty.
        window.global::<Shaping>().set_import_text("".into());
        shown();
        if in_card {
            window.global::<Panel>().invoke_go(IMPORT_PAGE.into());
        } else {
            window.global::<crate::Settings>().invoke_open(IMPORT_PAGE.into());
        }
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_import_edited(move || {
        // What was wrong with the text is not said of the text changed.
        let had = !held.borrow().import_problem.is_empty();
        held.borrow_mut().import_problem.clear();
        if had {
            shown();
        }
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_import(move || {
        let Some(window) = weak.upgrade() else { return };
        let text = window.global::<Shaping>().get_import_text().to_string();
        bring_in(&window, &held, &shown, &text, None);
    });
    let weak = window.as_weak();
    shaping.on_choose_file(move || {
        let Some(window) = weak.upgrade() else { return };
        // Answered on the window's thread through `picked`, which holds what the page shows.
        crate::pick::text(&window, |window, picked| {
            let (read, text, name) = picked.map_or((false, String::new(), String::new()), |(text, name)| (true, text, name));
            window.global::<Shaping>().invoke_picked(read, text.into(), name.into());
        });
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_picked(move |read, text, name| {
        let Some(window) = weak.upgrade() else { return };
        if !read {
            let mut state = held.borrow_mut();
            state.import_problem = state.words.file_unreadable.clone();
            drop(state);
            shown();
            return;
        }
        window.global::<Shaping>().set_import_text(text.clone());
        bring_in(&window, &held, &shown, &text, Some(&name));
    });
    let weak = window.as_weak();
    let held = state.clone();
    shaping.on_cancel_import(move || {
        if let Some(window) = weak.upgrade() {
            leave_import(&window, held.borrow().import_in_card);
        }
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_add_band(move || {
        let mut state = held.borrow_mut();
        if !state.tone.enabled || state.parametric.bands.len() >= MAX_BANDS {
            return;
        }
        // Flat, so that adding it changes nothing until it is moved, where there is no band yet.
        let hz = equalizer::next_band_hz(&state.parametric.bands);
        state.parametric.bands.push(Band { kind: Kind::Peak, hz, gain_db: 0., q: 1. }.held());
        let opened = state.parametric.bands.len() as i32 - 1;
        state.shaped(true);
        drop(state);
        shown();
        if let Some(window) = weak.upgrade() {
            window.global::<Shaping>().set_open(opened);
            window.global::<crate::Settings>().set_unfolded(true);
        }
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_remove_band(move |at| {
        let mut state = held.borrow_mut();
        if !state.tone.enabled || at < 0 || at as usize >= state.parametric.bands.len() {
            return;
        }
        state.parametric.bands.remove(at as usize);
        state.shaped(true);
        drop(state);
        if let Some(window) = weak.upgrade() {
            window.global::<crate::Settings>().set_unfolded(false);
        }
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_band_kind(move |at, kind| {
        let mut state = held.borrow_mut();
        let enabled = state.tone.enabled;
        let Some(band) = state.parametric.bands.get_mut(at.max(0) as usize).filter(|_| enabled) else { return };
        band.kind = Kind::ALL.get(kind.max(0) as usize).copied().unwrap_or_default();
        state.shaped(true);
        drop(state);
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_moved(move |kind, at, value, done| {
        let mut state = held.borrow_mut();
        let value = f64::from(value);
        match kind.as_str() {
            "hz" | "gain" | "q" | "preamp" => {
                if !state.tone.enabled {
                    return;
                }
                if kind == "preamp" {
                    state.parametric.preamp_db = Some(value.clamp(equalizer::MIN_PREAMP_DB, equalizer::MAX_PREAMP_DB));
                } else {
                    let Some(band) = state.parametric.bands.get_mut(at.max(0) as usize) else { return };
                    match kind.as_str() {
                        "hz" => band.hz = equalizer::rounded_hz(equalizer::hz_at(value)),
                        "gain" => band.gain_db = value,
                        _ => band.q = equalizer::rounded_q(10f64.powf(value)),
                    }
                    *band = band.held();
                }
                state.shaped(done);
            }
            _ => {
                let value = value as f32;
                let fx = &mut state.effects;
                match kind.as_str() {
                    "mix" => fx.voice_mix = value,
                    "width" => fx.width = value,
                    "balance" => fx.balance = value,
                    "reverb" => fx.reverb = value,
                    "crossfeed" => fx.crossfeed = value,
                    "rotate" => fx.rotate = value,
                    "seconds" => fx.rotate_seconds = value,
                    "fx-preamp" => fx.preamp_db = value,
                    _ => return,
                }
                effects::publish(state.effects.clone());
                if done {
                    state.keep_effects();
                }
            }
        }
        drop(state);
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_choose_automatic(move |automatic| {
        let mut state = held.borrow_mut();
        if !state.tone.enabled {
            return;
        }
        if automatic {
            state.parametric.preamp_db = None;
        } else if state.parametric.preamp_db.is_none() {
            // From where the automatic one had it, so that who decides does not change the level.
            let auto = equalizer::auto_preamp_db(&state.parametric.bands, equalizer::REFERENCE_RATE);
            state.parametric.preamp_db = Some(decimal(auto, 1).parse().unwrap_or(0.));
        }
        state.shaped(true);
        drop(state);
        shown();
    });
    let weak = window.as_weak();
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_reset_eq(move || {
        let mut state = held.borrow_mut();
        let was = (state.parametric.clone(), state.tone);
        // The curve back to flat and the tone to nothing; the curves kept under names stay.
        state.parametric.bands.clear();
        state.parametric.preamp_db = None;
        state.said.clear();
        state.tone = shaping::Tone { enabled: state.tone.enabled, ..shaping::Tone::default() };
        state.shaped(true);
        drop(state);
        shown();
        // Offered back for a moment, as a song taken out of a list is: a whole curve made by hand
        // is gone in one press (EqualizerPage's reset).
        let Some(window) = weak.upgrade() else { return };
        let (held, shown) = (held.clone(), shown.clone());
        crate::notice::offer_undo(&window, &crate::notice::words().reset, move || {
            let mut state = held.borrow_mut();
            (state.parametric, state.tone) = was;
            state.shaped(true);
            drop(state);
            shown();
        });
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_chip(move |at| {
        let mut state = held.borrow_mut();
        let Some(chip) = fx_chips(state.tape).get(at.max(0) as usize).copied() else { return };
        let fx = state.effects.clone();
        match chip {
            Fx::Off => {
                state.effects = Effects::default();
                // The only chip that speaks for both halves, and for the music played otherwise.
                if state.music.preset().is_some() {
                    state.music = MusicSpeed::default();
                    state.keep_music();
                }
            }
            Fx::Shape(id) => state.effects = effects::shape_of(id, &fx),
            Fx::Play(preset) => {
                // Pressed again, the song is played as it is again; with it, the room it brought.
                let chosen = (state.music.preset() != Some(preset)).then_some(preset);
                state.music = MusicSpeed::of(chosen);
                state.effects = Effects { reverb: chosen.map_or(0., |p| p.reverb), ..fx };
                state.keep_music();
            }
            // The chosen one pressed again is the way back to no voice.
            Fx::Voice(voice) if fx.voice == voice => state.effects = Effects { voice: effects::OFF.into(), voice_mix: 1., ..fx },
            Fx::Voice(voice) => state.effects = Effects { voice: voice.into(), voice_mix: effects::judged_mix(voice), ..fx },
        }
        effects::publish(state.effects.clone());
        state.keep_effects();
        drop(state);
        shown();
    });
    let (held, shown) = (state.clone(), answer.clone());
    shaping.on_switch_swap(move |on| {
        let mut state = held.borrow_mut();
        state.effects.swap = on;
        effects::publish(state.effects.clone());
        state.keep_effects();
        drop(state);
        shown();
    });
}

#[cfg(test)]
mod tests;

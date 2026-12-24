//! What moves with the music held to the phone's own code on made-up music
//! (data/spectrum-outputs.json, scripts/spectrum/SpectrumOutputs.kt), its numbers to the phone's
//! files, its colours to Spectrum.tsx's, and its row and its drawing to a headless window.

use std::collections::HashMap;

use serde::Deserialize;

use super::extras::{Aurora, Box as Shape, Sparks, Waterfall};
use super::view::{self, Shown, bright_of};
use super::*;
use crate::audio::spectrum::{BANDS, Heard, WAVE};

#[derive(Deserialize)]
struct Frame {
    seconds: f32,
    bands: Vec<f32>,
    level: f32,
    shown: Vec<f32>,
    loud: f32,
    line: Vec<f32>,
    breath: f32,
    beat: f32,
    rings: usize,
    bright: f32,
    sparks: Option<Vec<[f32; 4]>>,
    #[serde(rename = "roundSparks")]
    round_sparks: Option<Vec<[f32; 4]>>,
    clouds: Option<Vec<[f32; 4]>>,
}

#[derive(Deserialize)]
struct PhoneWaterfall {
    next: usize,
    picture: Vec<i32>,
    ordered: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outputs {
    view: Vec<Frame>,
    closed: Vec<f32>,
    waterfall: PhoneWaterfall,
    bright_of: Vec<(Vec<f32>, f32)>,
}

fn outputs() -> Outputs {
    serde_json::from_str(include_str!("../../../../../data/spectrum-outputs.json")).expect("data/spectrum-outputs.json is the phone's")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    view: HashMap<String, f64>,
    extras: HashMap<String, f64>,
    numbers: HashMap<String, serde_json::Value>,
    motion_colour_of: Vec<(Option<String>, Option<String>, String)>,
}

fn phone() -> Phone {
    serde_json::from_str(include_str!("../../../../../data/spectrum.json")).unwrap()
}

fn near(a: f32, b: f32, by: f32, what: &str) {
    assert!((a - b).abs() <= by, "{what}: {a}, the phone's {b}");
}

/// Every number the view and its extras work with is the phone's.
#[test]
fn shows_with_the_phones_numbers() {
    let d = phone();
    let ours: &[(&str, f64)] = &[
        ("PRESENCE_IN_S", f64::from(view::PRESENCE_IN_S)),
        ("PRESENCE_OUT_S", f64::from(view::PRESENCE_OUT_S)),
        ("RISE", f64::from(view::RISE)),
        ("FALL", f64::from(view::FALL)),
        ("LINE_FOLLOW", f64::from(view::LINE_FOLLOW)),
        ("MIN_FRAME_NS", view::MIN_FRAME_NS as f64),
        ("SCOPE_GAIN", f64::from(view::SCOPE_GAIN)),
        ("SEAM", view::SEAM as f64),
        ("GROW", f64::from(view::GROW)),
        ("GLOW_GROW", f64::from(view::GLOW_GROW)),
        ("BREATH_BASE_S", f64::from(view::BREATH_BASE_S)),
        ("BREATH_GAIN", f64::from(view::BREATH_GAIN)),
        ("BREATH_FLOOR", f64::from(view::BREATH_FLOOR)),
        ("BREATH_RISE", f64::from(view::BREATH_RISE)),
        ("BREATH_FALL_S", f64::from(view::BREATH_FALL_S)),
        ("PUNCH_GROW", f64::from(view::PUNCH_GROW)),
        ("PUNCH_FALL", f64::from(view::PUNCH_FALL)),
        ("GLOW_DP", f64::from(view::GLOW_DP)),
        ("RING_LINE_DP", f64::from(view::RING_LINE_DP)),
        ("BASS_BANDS", view::BASS_BANDS as f64),
        ("BEAT_OVER", f64::from(view::BEAT_OVER)),
        ("BEAT_LEAST", f64::from(view::BEAT_LEAST)),
        ("BEAT_GAP_NS", view::BEAT_GAP_NS as f64),
        ("MOST_RINGS", view::MOST_RINGS as f64),
        ("RING_NS", view::RING_NS as f64),
        ("RING_REACH_DP", f64::from(view::RING_REACH_DP)),
    ];
    assert_eq!(ours.len(), d.view.len(), "every one of SpectrumView's");
    for (name, value) in ours {
        let theirs = d.view.get(*name).unwrap_or_else(|| panic!("{name} is the phone's"));
        assert!((theirs - value).abs() < 1e-6, "{name}: {value}, the phone's {theirs}");
    }
    let extras: &[(&str, f64)] = &[
        ("COLUMNS", extras::COLUMNS as f64),
        ("RINGS", extras::RINGS as f64),
        ("STEP_SECONDS", f64::from(extras::STEP_SECONDS)),
        ("MOST", extras::MOST as f64),
        ("CLOUDS", extras::CLOUDS as f64),
    ];
    assert_eq!(extras.len(), d.extras.len());
    for (name, value) in extras {
        assert_eq!(d.extras.get(*name), Some(value), "{name}");
    }
    for (name, value) in colours::tests::numbers() {
        assert_eq!(d.numbers.get(*name).and_then(serde_json::Value::as_f64), Some(*value), "{name}");
    }
    assert_eq!(d.numbers.get("RECORD_BLACK").and_then(serde_json::Value::as_str), Some(colours::RECORD_BLACK));
    assert_eq!(d.numbers.get("EDGE_ROOM").and_then(serde_json::Value::as_f64), Some(f64::from(view::RING_REACH_DP)), "the room left for the rings is as far as they go");
}

/// The made-up music's frames, settled, breathed, listened to, laid down in the waterfall,
/// throwing sparks and lighting clouds, as the phone's own code does them frame for frame.
#[test]
fn shows_what_is_heard_as_the_phone_does() {
    let phone = outputs();
    let mut shown = Shown::default();
    let mut waterfall = Waterfall::default();
    // Its scale in the colour the harness tints it with (SpectrumOutputs.kt).
    waterfall.tint(0xff_33_66);
    let mut sparks = Sparks::default();
    let mut round_sparks = Sparks::default();
    let mut aurora = Aurora::default();
    let square = Shape { left: 100., top: 120., right: 340., bottom: 360. };
    let round = Shape { left: 50., top: 60., right: 290., bottom: 300. };
    let mut now_ns: i64 = 1_000_000_000;
    for (n, frame) in phone.view.iter().enumerate() {
        let seconds = frame.seconds;
        now_ns += (f64::from(seconds) * 1e9) as i64;
        let mut heard = Heard { level: frame.level, ..Heard::default() };
        heard.bands.copy_from_slice(&frame.bands);
        for (point, wave) in heard.wave.iter_mut().enumerate() {
            *wave = 0.6 * (point as f64 * 0.19 + n as f64 * 0.7).sin() as f32;
        }
        shown.settle(&heard, seconds);
        shown.breathe(&heard, seconds);
        let beat = shown.listen(&heard, now_ns, true);
        waterfall.settle(&shown.shown, seconds);
        let bright = bright_of(&shown.shown);
        sparks.settle(seconds, beat, bright, square, false);
        round_sparks.settle(seconds, beat, bright, round, true);
        aurora.settle(&shown.shown, seconds);

        for band in 0..BANDS {
            near(shown.shown[band], frame.shown[band], 1e-6, &format!("frame {n} band {band}"));
        }
        near(shown.loud, frame.loud, 1e-6, &format!("frame {n}'s loudness"));
        for point in 0..WAVE {
            near(shown.line[point], frame.line[point], 1e-5, &format!("frame {n}'s line at {point}"));
        }
        near(shown.breath, frame.breath, 1e-6, &format!("frame {n}'s breath"));
        near(beat, frame.beat, 1e-6, &format!("frame {n}'s beat"));
        assert_eq!(shown.rings.len(), frame.rings, "frame {n}'s rings");
        near(bright, frame.bright, 1e-6, &format!("frame {n}'s top"));
        let dots = |sparks: &Sparks| sparks.dots().map(|d| [d.x, d.y, d.radius, (d.alpha * 255.).round()]).collect::<Vec<_>>();
        for (ours, theirs, what) in [(dots(&sparks), &frame.sparks, "sparks"), (dots(&round_sparks), &frame.round_sparks, "sparks round a record")] {
            let Some(theirs) = theirs else { continue };
            assert_eq!(ours.len(), theirs.len(), "frame {n}'s {what}");
            for (a, b) in ours.iter().zip(theirs) {
                for i in 0..4 {
                    near(a[i], b[i], 2e-3, &format!("frame {n}'s {what}"));
                }
            }
        }
        if let Some(theirs) = &frame.clouds {
            let ours: Vec<[f32; 4]> = aurora.clouds(square).iter().flatten().map(|d| [d.x, d.y, d.radius, (d.alpha * 255.).round()]).collect();
            assert_eq!(ours.len(), theirs.len(), "frame {n}'s clouds");
            for (a, b) in ours.iter().zip(theirs) {
                for i in 0..4 {
                    near(a[i], b[i], 1e-3, &format!("frame {n}'s clouds"));
                }
            }
        }
    }
    for (point, (a, b)) in shown.closed().iter().zip(&phone.closed).enumerate() {
        near(*a, *b, 1e-5, &format!("the closed line at {point}"));
    }
    assert_eq!(waterfall.next(), phone.waterfall.next);
    assert_eq!(waterfall.picture().iter().map(|p| *p as i32).collect::<Vec<_>>(), phone.waterfall.picture, "the waterfall, in the scale of its colour");
    assert_eq!(waterfall.ordered(true).iter().map(|p| *p as i32).collect::<Vec<_>>(), phone.waterfall.ordered, "round a record, oldest first and fading");
    for (bands, bright) in &phone.bright_of {
        near(bright_of(bands), *bright, 1e-6, "brightOf");
    }
}

/// What moves with the music in the one colour Spectrum.tsx picks from the cover for each ground.
#[test]
fn picks_the_phones_colours() {
    let d = phone();
    for (main, ground, out) in &d.motion_colour_of {
        assert_eq!(colours::motion_colour_of(main.as_deref(), ground.as_deref()).to_lowercase(), out.to_lowercase(), "motionColourOf({main:?}, {ground:?})");
    }
}

/// The choices and their key are the phone's, the first (nothing) where none is kept; every
/// choice but nothing is drawn about each face or over the player; every language says them.
#[test]
fn chooses_as_the_phone_does() {
    let d = data();
    assert_eq!(d.key, "player:coverMotion");
    assert_eq!(d.motions, ["none", "spectrum", "ripple", "breathe", "punch", "scope", "spectrogram", "sparks", "aurora"]);
    for motion in &d.motions[1..] {
        let staged = ["sparks", "aurora", "breathe"].contains(&motion.as_str());
        assert!(staged || FACES.iter().all(|face| d.shapes[motion].contains_key(*face)), "{motion} is drawn about every face");
    }
    for (place, language) in crate::words::languages().iter().enumerate() {
        let w = crate::words::part_in::<Words>(place, "face");
        assert!(!w.motion.is_empty() && !w.motion_note.is_empty(), "{}", language.id);
        for motion in &d.motions {
            assert!(w.motions.get(motion).is_some_and(|said| !said.is_empty()), "{} says {motion}", language.id);
            assert!(motion == "none" || w.motion_notes.get(motion).is_some_and(|said| !said.is_empty()), "{} says what {motion} is", language.id);
        }
    }
}

/// The waterfall round a record: the newest at the top just left of the needle, the oldest just
/// right of it, the high pitches outside, nothing in the label or past the edge.
#[test]
fn lays_the_waterfall_round_a_record() {
    let round = Round::new(200, 40., 100.);
    let mut ordered = vec![0u32; extras::COLUMNS * BANDS];
    // The oldest column (0) red, the newest (95) green; the highest pitch's row blue in between.
    for row in 0..BANDS {
        ordered[row * extras::COLUMNS] = 0xFFFF0000;
        ordered[row * extras::COLUMNS + extras::COLUMNS - 1] = 0xFF00FF00;
    }
    ordered[50] = 0xFF0000FF;
    let pixels = round.draw(&ordered);
    let at = |x: usize, y: usize| &pixels[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4];
    assert_eq!(at(102, 5), [255, 0, 0, 255], "the oldest just right of the top");
    assert_eq!(at(97, 5), [0, 255, 0, 255], "the newest just left of it");
    assert_eq!(at(100, 100)[3], 0, "nothing in the label");
    assert_eq!(at(0, 0)[3], 0, "nothing past the edge");
    // Column 50 is a little past halfway round, clockwise from the top: at the foot, left of the middle.
    assert_eq!(at(84, 197), [0, 0, 255, 255], "the highest pitch outside");
}

/// The player in a window of Slint's own that draws nothing: the row opens its choices; a choice
/// is kept under the phone's key and drawn from what is heard; held still, nothing is.
#[cfg(test)]
mod window_tests {
    use std::time::Duration;

    use i_slint_backend_testing::{ElementQuery, mock_elapsed_time};
    use slint::platform::PointerEventButton;

    use super::super::*;
    use crate::{Choosing, Panel};

    #[test]
    fn a_choice_moves_with_what_is_heard() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(3);
        crate::player_panel::connect(&window);
        crate::face::connect(&window);
        STATE.with(|state| state.borrow_mut().tone = Some(Tone { analyzer: crate::audio::spectrum::Analyzer::new(TONE_RATE), frame: 0, heard: None }));
        window.set_player_open(true);
        window.set_is_playing(true);
        mock_elapsed_time(Duration::from_secs(1));
        let spectrum = window.global::<Spectrum>();
        assert_eq!(spectrum.get_motion(), 0, "nothing where nothing is kept");
        assert!(!spectrum.get_drawn());

        // The row, in the card's Look tab, opens the choices.
        window.global::<Panel>().invoke_show(2);
        mock_elapsed_time(Duration::from_millis(50));
        let row = ElementQuery::from_root(&window).match_accessible_label(spectrum.get_title().as_str()).find_first();
        row.expect("the row").mock_single_click(PointerEventButton::Left);
        mock_elapsed_time(Duration::from_millis(50));
        let choosing = window.global::<Choosing>();
        assert!(choosing.get_open(), "the choices in a card");
        assert_eq!(choosing.get_options().row_count(), data().motions.len());

        // The spectrum: kept as the phone keeps it, and bars up the cover from what is heard.
        choose(&window, 1);
        mock_elapsed_time(Duration::from_millis(50));
        assert_eq!(settings::read("player:coverMotion").as_deref(), Some("spectrum"));
        assert!(spectrum.get_drawn());
        assert!(spectrum.get_going(), "frames asked for while it plays");
        heard_for(&window, 2.);
        let tall = spectrum.get_bars().iter().filter(|bar| bar.height > 0.).count();
        assert!(tall > 10, "bars standing: {tall}");

        // Ripples leave the cover room to go out into.
        choose(&window, 2);
        mock_elapsed_time(Duration::from_millis(50));
        assert_eq!(spectrum.get_room(), 44.);
        heard_for(&window, 2.);
        assert!(spectrum.get_rings().iter().any(|ring| ring.alpha > 0.), "a ring going out on a beat");

        // Held still, none of it is drawn, and nothing is asked for.
        window.global::<Motion>().set_still(true);
        mock_elapsed_time(Duration::from_millis(50));
        assert!(!spectrum.get_drawn());
        assert!(!spectrum.get_going());
        window.global::<Motion>().set_still(false);

        // Put away into the tray, the music playing on: nothing looked at, nothing asked for;
        // back, as it was.
        put_away();
        assert!(!spectrum.get_going(), "no frames while the window is away");
        assert!(STATE.with(|state| !state.borrow().watching), "nothing looked at");
        assert!(spectrum.get_bars().iter().all(|bar| bar.height == 0.), "nothing kept to show");
        shown_again();
        assert!(spectrum.get_going(), "frames again once it is back");

                // Paused, what is shown dies down and the frames stop.
        choose(&window, 1);
        mock_elapsed_time(Duration::from_millis(50));
        heard_for(&window, 1.);
        STATE.with(|state| state.borrow_mut().tone = None);
        window.set_is_playing(false);
        mock_elapsed_time(Duration::from_millis(50));
        heard_for(&window, 2.);
        frame(&window, 1.);
        frame(&window, 100.);
        assert!(!spectrum.get_going(), "nothing left to show");
        assert!(spectrum.get_bars().iter().all(|bar| bar.height == 0.));
    }
}

/// What a frame costs the window's thread for each choice, the made-up music heard and laid down
/// in a headless window (what the renderer then takes is measured with JUKEBOX_BENCH):
/// `cargo test --release -- --ignored a_frames_cost --nocapture`.
#[test]
#[ignore = "measures, in a release build: cargo test --release -- --ignored --nocapture"]
fn a_frames_cost() {
    use std::time::Instant;
    let folder = tempfile::tempdir().unwrap();
    settings::keep_in(&folder.path().join("jukebox.db"));
    let (window, _) = crate::presses_tests::library(3);
    crate::face::connect(&window);
    window.set_player_open(true);
    window.set_is_playing(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    for (at, motion) in data().motions.iter().enumerate().skip(1) {
        for face in [0, 1] {
            STATE.with(|state| state.borrow_mut().tone = Some(Tone { analyzer: crate::audio::spectrum::Analyzer::new(TONE_RATE), frame: 0, heard: None }));
            choose(&window, at);
            want(&window, true, true);
            STATE.with(|state| state.borrow_mut().place = Some(SpectrumPlace { x: 80., y: 90., size: 460., face, corner: 10. }));
            heard_for(&window, 1.);
            let frames = 600;
            let began = Instant::now();
            for n in 0..frames {
                frame(&window, 1000. + n as f32 * 16.7);
            }
            let each = began.elapsed().as_secs_f64() * 1e6 / f64::from(frames);
            println!("{motion} over {}: {each:.0} µs a frame", FACES[face as usize]);
        }
    }
}

/// Every motion but none is drawn in the cover's colour, so for every one the cover is read:
/// asked only for some, the spectrogram stayed grey song after song.
#[test]
fn every_motion_reads_the_cover() {
    for motion in &data().motions {
        assert_eq!(super::wants_colours(motion), motion != "none", "{motion}");
    }
}

/// Asked from the player's card of settings, what moves with the music is chosen on a page of the
/// card, not on a card of its own over it; from anywhere else, on a card.
#[test]
fn the_motion_is_chosen_on_a_page_of_the_players_card() {
    use slint::ComponentHandle;
    let (window, _) = crate::presses_tests::library(1);
    super::connect(&window);
    let panel = window.global::<crate::Panel>();
    panel.set_open(true);
    panel.invoke_show(2);
    window.global::<crate::Spectrum>().invoke_ask();
    let choosing = window.global::<crate::Choosing>();
    assert_eq!(panel.get_page().as_str(), "choose");
    assert!(choosing.get_open() && choosing.get_paged(), "a page of the card");
    panel.invoke_up();
    assert_eq!(panel.get_page().as_str(), "");
    assert!(!choosing.get_open());
    panel.set_open(false);
    window.global::<crate::Spectrum>().invoke_ask();
    assert!(choosing.get_open() && !choosing.get_paged(), "a card of its own");
}

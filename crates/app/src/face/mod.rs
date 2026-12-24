//! What stands where the cover is in the player (the phone's ui/coverLook.ts, CoverFace.tsx and
//! CoverLookSettings.tsx; the window's side is ui/face.slint): the cover, or for a song a record
//! with the cover for its label and an arm over it if asked for, for a tape a cassette. Chosen in
//! the player's Look tab and on Settings › Player look, under the phone's keys in the shared
//! database (`player:songLook`, `player:tapeLook`, `player:tonearm`), the first of each choice
//! where none is kept. The record and the reels are turned by [`turn`] from the player's readings,
//! the arm drawn by [`arm`]. The phone's measures, colours and timings come from its own files
//! (data/face.json, scripts/export-phone.mjs).
//!
//! What moves with the music round it (`player:coverMotion`: a spectrum, ripples and the rest,
//! drawn from what is heard) is [music]'s.
pub mod music;

use std::cell::RefCell;
use std::sync::LazyLock;
use std::time::Instant;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::settings;
use crate::{AppWindow, Face, FacePaint, Motion};
pub use jukebox_logic::face::*;
use turn::{Reading, Reels, SongTurn, Stretch};

/// Which of [looks] is kept under [key]: the first where none is, or one the phone does not have.
fn chosen(key: &str, looks: &[String]) -> usize {
    settings::read(key).and_then(|kept| looks.iter().position(|look| *look == kept)).unwrap_or(0)
}

/// What the player shows: a record for a song, a cassette for a tape, and the arm, as kept; or as
/// JUKEBOX_FACE=<record|cassette|arm> says, for pictures, keeping nothing (`arm` is the record with
/// its arm).
fn choices() -> (usize, usize, bool) {
    let d = data();
    let kept = (chosen(&d.keys.song, &d.song_looks), chosen(&d.keys.tape, &d.tape_looks), settings::read(&d.keys.tonearm).as_deref() == d.tonearm.get(1).map(String::as_str));
    match std::env::var("JUKEBOX_FACE").as_deref() {
        Ok("record") => (1, kept.1, false),
        Ok("cassette") => (kept.0, 1, kept.2),
        Ok("arm") => (1, kept.1, true),
        _ => kept,
    }
}

/// The record's and the reels' turning, the arm as last drawn, and how wide the record is drawn.
#[derive(Default)]
struct State {
    song: Option<SongTurn>,
    reels: Reels,
    handed: i32,
    side: f32,
    arm: Option<(u32, i64)>,
    played: f64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Milliseconds of the clock the turning goes by.
fn now() -> f64 {
    START.elapsed().as_secs_f64() * 1000.
}

/// A stretch as the window's `Turning` takes it: counted, so that the same stretch handed again
/// begins again, and its whole turns taken off, which a record turned for hours would otherwise
/// pile up past what a float of the window holds finely.
fn handed(state: &mut State, stretch: Stretch) -> crate::Stretch {
    state.handed = state.handed.wrapping_add(1);
    let whole = stretch.from.floor();
    crate::Stretch {
        handed: state.handed,
        from: (stretch.from - whole) as f32,
        to: (stretch.to - whole) as f32,
        lead: stretch.lead as f32,
        ease: stretch.ease as i32,
        rate: stretch.rate as f32,
        run: stretch.run as f32,
    }
}

fn paint() -> FacePaint {
    let d = data();
    let style = |name: &str| d.styles.get(name).unwrap_or_else(|| panic!("the style {name} is the phone's"));
    let fill = |name: &str| crate::theme::parse(style(name).fill.as_deref().unwrap_or_else(|| panic!("{name} has a fill")));
    let edge = |name: &str| crate::theme::parse(style(name).edge.as_deref().unwrap_or_else(|| panic!("{name} has an edge")));
    // A border in points; a hairline is the screen's pixel, which the window draws as Sizes.hairline.
    let width = |name: &str| style(name).edge_width.as_ref().and_then(serde_json::Value::as_f64).unwrap_or(0.) as f32;
    let stops = d
        .record
        .sheen
        .iter()
        .zip(&d.record.sheen_at)
        .map(|(colour, at)| i_slint_core::graphics::GradientStop { color: crate::theme::parse(colour), position: *at as f32 })
        .collect::<Vec<_>>();
    FacePaint {
        disc: fill("disc"),
        groove: edge("groove"),
        run_out: edge("runOut"),
        run_out_edge: width("runOut"),
        body: fill("body"),
        body_edge: edge("body"),
        screw: fill("screw"),
        label: fill("label"),
        head: fill("head"),
        hole: fill("hole"),
        slot: fill("slot"),
        slot_round: style("slot").round as f32,
        window: fill("window"),
        window_edge: edge("window"),
        window_edge_width: width("window"),
        pack: fill("pack"),
        hub: fill("hub"),
        hub_hole: fill("hubHole"),
        spoke: fill("spoke"),
        spoke_round: style("spoke").round as f32,
        // From the top left corner to the bottom right, as the phone's LinearGradient lies.
        sheen: slint::Brush::LinearGradient(i_slint_core::graphics::LinearGradientBrush::new(135., stops)),
    }
}

fn show_words(window: &AppWindow) {
    let w = words();
    let face = window.global::<Face>();
    face.set_songs(w.songs.into());
    face.set_tapes(w.tapes.into());
    face.set_cover(w.cover.into());
    face.set_record(w.record.into());
    face.set_cassette(w.cassette.into());
    face.set_note(w.note.into());
    face.set_tonearm_title(w.tonearm.into());
    face.set_tonearm_note(w.tonearm_note.into());
}

/// The arm drawn again where it has moved by a twentieth of a degree, or the record is drawn at
/// another size: the phone draws it again at every reading that moves it.
fn draw_arm(window: &AppWindow, state: &mut State) {
    let face = window.global::<Face>();
    if !face.get_tonearm() || state.side <= 0. {
        return;
    }
    let side = (state.side * window.window().scale_factor()).round() as u32;
    let turn = arm::turn_at(state.played);
    let step = (turn * 20.).round() as i64;
    if side == 0 || state.arm == Some((side, step)) {
        return;
    }
    if let Some(pixels) = arm::picture(side, turn as f32) {
        state.arm = Some((side, step));
        face.set_arm(Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, side, side)));
    }
}

/// The player read again: the record or the reels turned as the phone turns them, the reels wound,
/// the arm moved.
fn read(window: &AppWindow, look: i32, position: f32, playing: bool, live: bool) {
    let still = window.global::<Motion>().get_still();
    let duration = f64::from(window.get_duration());
    let position = f64::from(position);
    let played = if duration > 0. { position / duration } else { 0. };
    let now = now();
    let face = window.global::<Face>();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.played = played;
        if look == 1 {
            let reading = Reading {
                position,
                live,
                turning: playing && live && !still,
                // The music plays at its own speed on the desktop.
                speed: 1.,
                track: crate::playing::playing_id().unwrap_or_default(),
                still,
            };
            let stretch = match state.song.as_mut() {
                Some(song) => song.read(&reading, now),
                None => {
                    let song = SongTurn::new(&reading, now);
                    let at = Stretch::at(song.turn_at(now));
                    state.song = Some(song);
                    state.song.as_mut().and_then(|song| song.read(&reading, now)).or(Some(at))
                }
            };
            if let Some(stretch) = stretch {
                let handed = handed(&mut state, stretch);
                face.set_record_turn(handed);
            }
            if live {
                draw_arm(window, &mut state);
            }
        } else if look == 2 {
            if let Some(stretch) = state.reels.read(playing && live && !still, now) {
                let handed = handed(&mut state, stretch);
                face.set_reels_turn(handed);
            }
            face.set_left_wound(arm::wound_to(1. - played, HUB) as f32);
            face.set_right_wound(arm::wound_to(played, HUB) as f32);
        }
    });
}

/// The Look tab's words and choices put in, and what it and the player ask of src/face answered.
/// The player's looks as they are kept now, the paired phone's having arrived (sync).
pub fn looks_arrived(window: &AppWindow) {
    let face = window.global::<Face>();
    let (song, tape, tonearm) = choices();
    face.set_song_look(song as i32);
    face.set_tape_look(tape as i32);
    face.set_tonearm(tonearm);
}

pub fn connect(window: &AppWindow) {
    let d = data();
    let face = window.global::<Face>();
    show_words(window);
    face.set_paint(paint());
    face.set_grooves(std::rc::Rc::new(slint::VecModel::from(d.record.lines.iter().map(|share| *share as f32).collect::<Vec<_>>())).into());
    face.set_label(d.record.label as f32);
    face.set_cassette_tall(d.cassette.tall as f32);
    face.set_window_tall(d.cassette.window as f32);
    face.set_hub(HUB as f32);
    face.set_stand_in_label(d.stand_in_label as f32);
    let (song, tape, tonearm) = choices();
    face.set_song_look(song as i32);
    face.set_tape_look(tape as i32);
    face.set_tonearm(tonearm);

    let weak = window.as_weak();
    face.on_choose_song(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let looks = &data().song_looks;
        let at = (at.max(0) as usize).min(looks.len() - 1);
        settings::write(&data().keys.song, &looks[at]);
        window.global::<Face>().set_song_look(at as i32);
    });
    let weak = window.as_weak();
    face.on_choose_tape(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let looks = &data().tape_looks;
        let at = (at.max(0) as usize).min(looks.len() - 1);
        settings::write(&data().keys.tape, &looks[at]);
        window.global::<Face>().set_tape_look(at as i32);
    });
    let weak = window.as_weak();
    face.on_choose_tonearm(move |on| {
        let Some(window) = weak.upgrade() else { return };
        settings::write(&data().keys.tonearm, &data().tonearm[usize::from(on)]);
        window.global::<Face>().set_tonearm(on);
        // Drawn now, where the needle is, rather than at the next reading.
        STATE.with(|state| draw_arm(&window, &mut state.borrow_mut()));
    });
    // One come to stand there begins where the song is, as the phone's does as it is put in.
    face.on_began(|look| {
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            if look == 1 {
                state.song = None;
            } else {
                state.reels = Reels::default();
            }
        });
    });
    let weak = window.as_weak();
    face.on_read(move |look, position, playing, live| {
        if let Some(window) = weak.upgrade() {
            read(&window, look, position, playing, live);
        }
    });
    let weak = window.as_weak();
    face.on_sized(move |side| {
        let Some(window) = weak.upgrade() else { return };
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.side = side;
            draw_arm(&window, &mut state);
        });
    });
    let weak = window.as_weak();
    face.on_scrubbed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let under = (at >= 0.).then_some(f64::from(at));
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            let stretch = state.song.as_mut().and_then(|song| song.scrubbed(under, now()));
            if let Some(stretch) = stretch {
                let handed = handed(&mut state, stretch);
                window.global::<Face>().set_record_turn(handed);
            }
        });
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show_words(&window);
        }
    });
    music::connect(window);
}

/// Whether the player's cover, as last made, is a paper sleeve standing in for none.
pub fn stand_in_is(window: &AppWindow, sleeve: bool) {
    window.global::<Face>().set_stand_in(sleeve);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The choices and their keys are the phone's, the first of each where none is kept; every
    /// style the window paints with is there and read.
    #[test]
    fn chooses_under_the_phones_keys() {
        let d = data();
        assert_eq!((d.keys.song.as_str(), d.keys.tape.as_str(), d.keys.tonearm.as_str()), ("player:songLook", "player:tapeLook", "player:tonearm"));
        assert_eq!(d.song_looks, ["cover", "record"]);
        assert_eq!(d.tape_looks, ["cover", "cassette"]);
        assert_eq!(d.tonearm, ["off", "on"]);
        assert_eq!(chosen("no such key", &d.song_looks), 0);
        let painted = paint();
        assert!(painted.disc.alpha() == 255 && painted.groove.alpha() > 0 && painted.run_out_edge > 0.);
    }
}

/// The player in a window of Slint's own that draws nothing: what is chosen in its card's Look
/// tab is what stands where the cover is, kept under the phone's keys.
#[cfg(test)]
mod window_tests {
    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementQuery, mock_elapsed_time};
    use slint::ComponentHandle;
    use slint::platform::PointerEventButton;

    use crate::{AppWindow, Face, Motion, Panel, Tape, settings};

    fn count(window: &AppWindow, id: &str) -> usize {
        ElementQuery::from_root(window).match_id(id).find_all().len()
    }

    fn press(window: &AppWindow, label: &str, nth: usize) {
        let found = ElementQuery::from_root(window).match_accessible_label(label).find_all();
        found.get(nth).unwrap_or_else(|| panic!("{label} is there")).mock_single_click(PointerEventButton::Left);
        mock_elapsed_time(Duration::from_millis(50));
    }

    #[test]
    fn choosing_a_look_changes_the_players_face() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(3);
        crate::player_panel::connect(&window);
        super::connect(&window);
        window.set_player_open(true);
        mock_elapsed_time(Duration::from_secs(1));
        let face = window.global::<Face>();
        assert_eq!(face.get_song_look(), 0, "the cover where nothing is kept");
        assert_eq!((count(&window, "Player::plain-cover"), count(&window, "CoverFace::record")), (1, 0));

        // The card at its Look tab: a record for songs.
        window.global::<Panel>().invoke_show(2);
        mock_elapsed_time(Duration::from_millis(50));
        press(&window, &face.get_record(), 0);
        assert_eq!(face.get_song_look(), 1);
        assert_eq!(settings::read("player:songLook").as_deref(), Some("record"), "kept as the phone keeps it");
        assert_eq!((count(&window, "Player::plain-cover"), count(&window, "CoverFace::record")), (0, 1), "a record in the cover's place");

        // Playing, it turns; held still, it stands upright.
        window.set_is_playing(true);
        window.set_position(1.);
        mock_elapsed_time(Duration::from_millis(250));
        assert!(face.get_record_turn().rate > 0., "turning while it plays");
        window.global::<Motion>().set_still(true);
        mock_elapsed_time(Duration::from_millis(250));
        let still = face.get_record_turn();
        assert_eq!((still.from, still.to, still.rate), (0., 0., 0.), "upright, held still");
        window.global::<Motion>().set_still(false);

        // The arm over it, drawn.
        assert!(!face.get_tonearm());
        let switch = ElementQuery::from_root(&window).match_accessible_label(face.get_tonearm_title().as_str()).match_accessible_role(AccessibleRole::Switch).find_first();
        switch.expect("the arm's switch").mock_single_click(PointerEventButton::Left);
        mock_elapsed_time(Duration::from_millis(50));
        assert!(face.get_tonearm());
        assert_eq!(settings::read("player:tonearm").as_deref(), Some("on"));
        assert!(face.get_arm().size().width > 0, "the arm drawn");

        // A tape stands as the cover until a cassette is chosen for tapes; a song's record is not a tape's.
        window.global::<Tape>().set_playing(true);
        mock_elapsed_time(Duration::from_millis(50));
        assert_eq!((count(&window, "Player::plain-cover"), count(&window, "CoverFace::record")), (1, 0));
        press(&window, &face.get_cassette(), 0);
        assert_eq!(settings::read("player:tapeLook").as_deref(), Some("cassette"));
        assert_eq!(count(&window, "CoverFace::cassette"), 1, "a cassette in the cover's place");
        window.global::<Tape>().set_playing(false);

        // And back to the cover for songs: the first of the two chips named so.
        press(&window, &face.get_cover(), 0);
        assert_eq!(settings::read("player:songLook").as_deref(), Some("cover"));
        assert_eq!((count(&window, "Player::plain-cover"), count(&window, "CoverFace::record")), (1, 0));
    }
}

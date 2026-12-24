//! What stands where the cover is in the player (the phone's ui/coverLook.ts, CoverFace.tsx and
//! CoverLookSettings.tsx; the window's side is ui/face.slint): the cover, or for a song a record
//! with the cover for its label and an arm over it if asked for, for a tape a cassette. Chosen in
//! the player's Look tab and on Settings › Player look, under the phone's keys in the shared
//! database (`player:songLook`, `player:tapeLook`, `player:tonearm`), the first of each choice
//! where none is kept. The record and the reels are turned by [`turn`] from the player's readings,
//! the arm drawn by [`arm`]. The phone's measures, colours and timings come from its own files
//! (data/face.json, scripts/export-phone.mjs). What is put into the window is the window's (crates/app,
//! face/).
//!
//! What moves with the music round it (`player:coverMotion`: a spectrum, ripples and the rest,
//! drawn from what is heard) is [music]'s.

pub mod arm;
pub mod music;
pub mod turn;

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;


#[derive(Deserialize)]
pub struct Keys {
    pub song: String,
    pub tape: String,
    pub tonearm: String,
}

#[derive(Deserialize)]
pub struct Record {
    pub lines: Vec<f64>,
    pub label: f64,
    pub sheen: Vec<String>,
    #[serde(rename = "sheenAt")]
    pub sheen_at: Vec<f64>,
}

#[derive(Deserialize)]
pub struct Cassette {
    pub tall: f64,
    pub window: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turning {
    pub ease_ms: f64,
    pub spin_ms: f64,
    pub spin_ms_a_turn: f64,
    pub seek_gap_s: f64,
    pub drift_s: f64,
    pub catch_up_ms: f64,
    pub settle_ms: f64,
    pub coast_s: f64,
    pub run_s: f64,
    pub spin_all: f64,
    pub spin_most: f64,
}

/// One of CoverFace's styles: its fill, its border's colour and width (`hairline`, one pixel of
/// the screen, or points), its corner.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub fill: Option<String>,
    pub edge: Option<String>,
    pub edge_width: Option<serde_json::Value>,
    pub round: f64,
}

#[derive(Deserialize)]
pub struct TonearmView {
    pub body: String,
    pub shine: String,
    pub cartridge: String,
    pub rim: String,
    pub offset: f64,
}

/// The phone's, as scripts/export-phone.mjs reads them out of its files.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    pub keys: Keys,
    pub song_looks: Vec<String>,
    pub tape_looks: Vec<String>,
    pub tonearm: Vec<String>,
    pub record_turn_ms: f64,
    pub reel_turn_ms: f64,
    pub pivot: [f64; 2],
    pub arm: f64,
    pub grooves: [f64; 2],
    pub record: Record,
    pub cassette: Cassette,
    pub stand_in_label: f64,
    pub turning: Turning,
    pub styles: HashMap<String, Style>,
    pub tonearm_view: TonearmView,
    // The phone's answers, which the tests hold the desktop to.
    #[cfg(any(test, feature = "testing"))]
    pub wound_to: Vec<(Option<f64>, f64, f64)>,
    #[cfg(any(test, feature = "testing"))]
    pub arm_turn: Vec<[f64; 3]>,
    #[cfg(any(test, feature = "testing"))]
    pub spun_through: Vec<[f64; 2]>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| serde_json::from_str(include_str!("../../data/face.json")).expect("data/face.json is the phone's"));

pub fn data() -> &'static Data {
    &DATA
}

/// How big a reel's hub is for how much tape it can hold, as CoverFace's Reels draws it.
pub const HUB: f64 = 0.42;

/// The Look tab's words in the language in use.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub songs: String,
    pub tapes: String,
    pub cover: String,
    pub record: String,
    pub cassette: String,
    pub note: String,
    pub tonearm: String,
    pub tonearm_note: String,
}

pub fn words() -> Words {
    (*crate::words::part::<Words>("face")).clone()
}

/// The words of Settings › Player look, for Settings' search.
pub fn words_of() -> Vec<String> {
    let w = words();
    let mut all: Vec<String> = [w.songs, w.tapes, w.cover, w.record, w.cassette, w.note, w.tonearm, w.tonearm_note].into();
    all.extend(music::words_of());
    all
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A reel wound and the arm turned as the phone's own code has them (data/face.json).
    #[test]
    fn winds_and_turns_as_the_phone_does() {
        for (share, hub, out) in &data().wound_to {
            let got = arm::wound_to(share.unwrap_or(f64::NAN), *hub);
            assert!((got - out).abs() < 1e-12, "woundTo({share:?}, {hub}) = {got}, the phone's {out}");
        }
        for [from, size, out] in &data().arm_turn {
            let got = arm::arm_turn(from * size, *size);
            assert!((got - out).abs() < 1e-9, "armTurn({from}, {size}) = {got}, the phone's {out}");
        }
    }

    /// Every language says every word of the Look tab.
    #[test]
    fn says_the_look_in_every_language() {
        for (place, language) in crate::words::languages().iter().enumerate() {
            let w = crate::words::part_in::<Words>(place, "face");
            for said in [&w.songs, &w.tapes, &w.cover, &w.record, &w.cassette, &w.note, &w.tonearm, &w.tonearm_note] {
                assert!(!said.is_empty(), "{}", language.id);
            }
        }
    }

    /// The arm's picture is drawn, and something of it is where the plinth stands.
    #[test]
    fn draws_the_arm() {
        let side = 200;
        let pixels = arm::picture(side, arm::turn_at(0.) as f32).expect("drawn");
        let at = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
        let [px, py] = data().pivot;
        assert_eq!(at((px * f64::from(side)) as u32, (py * f64::from(side)) as u32), 255, "the plinth");
        assert_eq!(at(side / 2, side / 2), 0, "nothing over the label");
    }
}

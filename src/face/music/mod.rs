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
//!
//! Here are the phone's numbers and words; what is worked out at each frame and laid down is the
//! window's (crates/app, face/music/).

pub mod colours;
pub mod extras;
pub mod view;

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

/// Where one choice is drawn about what stands where the cover is (Spectrum.tsx's Shape): what is
/// drawn, the band it is in (shares of the height) or the ring (shares of half the width), how far
/// in it is cut where what stands there is narrower than its square, whether it is darkened under,
/// and its corner (-1 for the cover's own, otherwise in points at a side of 300).
#[derive(Deserialize, Clone, Debug)]
pub struct ShapeData {
    pub mode: String,
    pub room: Option<[f32; 2]>,
    pub ring: Option<[f32; 2]>,
    pub inset: Option<[f32; 2]>,
    pub shade: Option<bool>,
    pub corner: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct Numbers {
    pub glass_strength: f32,
    pub cassette_inset: f32,
}

/// The phone's, as scripts/spectrum/export.mjs reads them out of its files.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    pub key: String,
    pub motions: Vec<String>,
    pub shapes: HashMap<String, HashMap<String, ShapeData>>,
    pub room_taken: HashMap<String, f32>,
    pub numbers: Numbers,
}

static DATA: LazyLock<Data> = LazyLock::new(|| serde_json::from_str(include_str!("../../../data/spectrum.json")).expect("data/spectrum.json is the phone's"));

pub fn data() -> &'static Data {
    &DATA
}

/// The size at which the phone's shapes were worked out, for a cassette's corner.

/// The words of the row and of its choices, in the language in use.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub motion: String,
    pub motion_note: String,
    pub motions: HashMap<String, String>,
    pub motion_notes: HashMap<String, String>,
}

pub fn words() -> Words {
    (*crate::words::part::<Words>("face")).clone()
}

/// The words of the row and its choices, for Settings' search.
pub fn words_of() -> Vec<String> {
    let w = words();
    let mut all = vec![w.motion, w.motion_note];
    for motion in &data().motions {
        all.extend(w.motions.get(motion).cloned());
        all.extend(w.motion_notes.get(motion).cloned());
    }
    all
}

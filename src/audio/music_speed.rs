//! The music's speed and pitch, and the two ways of playing it otherwise that are made of them:
//! Nightcore, faster and higher as a record played too fast, and Slowed, slower and lower in a
//! large room (the phone's PLAY_PRESETS and playPresetFor in player/effects.ts, the pitch's
//! arithmetic in player/playback.ts). Which of them is on is worked out from the speed and the
//! pitch, never remembered, as on the phone. They are kept as the phone keeps them, beside the
//! database in a file of their own (MusicSpeed.kt's preferences `jukebox.music`: `speed`,
//! `pitch`), and are the music's alone: a tape plays at its own speed at its own pitch.
//!
//! The player makes them with Sonic (sonic.rs), song by song where a tape's speed is made.

use std::path::Path;

use serde_json::{Value, json};

/// One way of playing the music otherwise: its speed, how many semitones higher, and how much of
/// the room (the effects' reverb) comes with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayPreset {
    pub id: &'static str,
    pub speed: f64,
    pub semitones: f64,
    pub reverb: f32,
}

/// Nightcore and Slowed, in the phone's order (PLAY_PRESETS).
pub const PLAY_PRESETS: [PlayPreset; 2] = [
    PlayPreset { id: "nightcore", speed: 1.25, semitones: 4., reverb: 0. },
    PlayPreset { id: "slowed", speed: 0.8, semitones: -4., reverb: 0.35 },
];

/// The pitch control's range in semitones, a fifth either way, its step, and how near nought is
/// taken for it (playback.ts PITCH).
const PITCH_LEAST: f64 = -7.;
const PITCH_MOST: f64 = 7.;
const PITCH_STEP: f64 = 1.;
const PITCH_DETENT: f64 = 0.7;

/// JavaScript's Math.round: halves up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The nearest number of semitones a pitch may be at (playback.ts snap with PITCH).
fn snap_semitones(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.;
    }
    let held = value.clamp(PITCH_LEAST, PITCH_MOST);
    if held.abs() <= PITCH_DETENT {
        return 0.;
    }
    let stepped = PITCH_LEAST + js_round((held - PITCH_LEAST) / PITCH_STEP) * PITCH_STEP;
    js_round(stepped).clamp(PITCH_LEAST, PITCH_MOST)
}

/// Semitones as the multiplier of every frequency the player is set with (multiplierOf).
pub fn multiplier_of(semitones: f64) -> f64 {
    2f64.powf(snap_semitones(semitones) / 12.)
}

/// The multiplier the player holds read back as semitones (semitonesOf).
pub fn semitones_of(multiplier: f64) -> f64 {
    if !multiplier.is_finite() || multiplier <= 0. {
        return 0.;
    }
    snap_semitones(12. * multiplier.log2())
}

/// Which of the two the player is at, by its speed and its pitch, if either (playPresetFor).
pub fn play_preset_for(speed: f64, pitch: f64) -> Option<&'static PlayPreset> {
    let semitones = semitones_of(pitch);
    PLAY_PRESETS.iter().find(|preset| (preset.speed - speed).abs() < 0.001 && preset.semitones == semitones)
}

/// The music's speed and pitch as the player holds them, floats as on the phone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MusicSpeed {
    pub speed: f32,
    pub pitch: f32,
}

impl Default for MusicSpeed {
    fn default() -> MusicSpeed {
        MusicSpeed { speed: 1., pitch: 1. }
    }
}

impl MusicSpeed {
    /// The speed and pitch [preset] plays at, none for the music as it is.
    pub fn of(preset: Option<&PlayPreset>) -> MusicSpeed {
        preset.map_or_else(MusicSpeed::default, |preset| MusicSpeed {
            speed: preset.speed as f32,
            pitch: multiplier_of(preset.semitones) as f32,
        })
    }

    /// Which of the two this is, if either.
    pub fn preset(self) -> Option<&'static PlayPreset> {
        play_preset_for(f64::from(self.speed), f64::from(self.pitch))
    }

    /// As kept at [path]: one for anything not kept or not making sense (MusicSpeed.restore).
    pub fn read(path: &Path) -> MusicSpeed {
        let kept: Value = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
        let read = |key: &str| kept.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite() && *v > 0.).unwrap_or(1.);
        MusicSpeed { speed: read("speed"), pitch: read("pitch") }
    }

    pub fn write(self, path: &Path) -> std::io::Result<()> {
        crate::places::write_whole(path, &json!({ "speed": self.speed, "pitch": self.pitch }).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone() -> Value {
        serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/shaping.json"))).unwrap()
    }

    /// Nightcore and Slowed are the phone's, which a speed and a pitch are as the phone says
    /// (the pitch as the player holds it, a float, among them), and semitones become the
    /// multiplier and come back from it as on the phone.
    #[test]
    fn plays_otherwise_as_the_phone_does() {
        let phone = phone();
        let effects = &phone["effects"];
        let theirs: Vec<(String, f64, f64, f64)> = effects["play"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_str().unwrap().into(), p["speed"].as_f64().unwrap(), p["semitones"].as_f64().unwrap(), p["reverb"].as_f64().unwrap()))
            .collect();
        let ours: Vec<(String, f64, f64, f64)> = PLAY_PRESETS.iter().map(|p| (p.id.into(), p.speed, p.semitones, f64::from(p.reverb))).collect();
        assert_eq!(ours.len(), theirs.len());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            assert_eq!((&ours.0, ours.1, ours.2), (&theirs.0, theirs.1, theirs.2));
            assert!((ours.3 - theirs.3).abs() < 1e-6);
        }
        for case in effects["playFor"].as_array().unwrap() {
            let (speed, pitch) = (case[0].as_f64().unwrap(), case[1].as_f64().unwrap());
            assert_eq!(play_preset_for(speed, pitch).map(|p| p.id), case[2].as_str(), "{case}");
        }
        for case in effects["multiplierOf"].as_array().unwrap() {
            let semitones = case[0].as_f64().unwrap_or(f64::NAN);
            assert_eq!(multiplier_of(semitones), case[1].as_f64().unwrap(), "{case}");
        }
        for case in effects["semitonesOf"].as_array().unwrap() {
            assert_eq!(semitones_of(case[0].as_f64().unwrap()), case[1].as_f64().unwrap(), "{case}");
        }
        // What each is played at is read back as itself, through the player's floats.
        for preset in &PLAY_PRESETS {
            assert_eq!(MusicSpeed::of(Some(preset)).preset().map(|p| p.id), Some(preset.id));
        }
        assert_eq!(MusicSpeed::default().preset(), None);
    }

    /// Kept beside the database and read back; nothing kept, or nonsense, is the music as it is.
    #[test]
    fn keeps_the_music_speed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("music.json");
        assert_eq!(MusicSpeed::read(&path), MusicSpeed::default());
        let nightcore = MusicSpeed::of(Some(&PLAY_PRESETS[0]));
        nightcore.write(&path).unwrap();
        assert_eq!(MusicSpeed::read(&path), nightcore);
        std::fs::write(&path, r#"{"speed":-1,"pitch":"x"}"#).unwrap();
        assert_eq!(MusicSpeed::read(&path), MusicSpeed::default());
    }
}

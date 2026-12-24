//! The music's shape on the player's side, and where each part of it is kept: the equalizer and
//! then the effects over every chunk the mixer renders (the phone's EqualizerProcessor and
//! EffectsProcessor, in its order: levelled, mixed, equalized, then the effects), and the files
//! they are read from and written to, as the phone's AudioEffects/EffectsStore keep them, a
//! backup's among them (writeSound).

use std::path::Path;

use serde_json::{Map, Value};

use super::effects::{self, Effects, EffectsStage};
use super::equalizer::{self, Equalizer, Parametric};
use super::loudness;

/// The equalizer and the effects for the player's chunks, at the card's rate.
pub struct Shaper {
    equalizer: Equalizer,
    effects: EffectsStage,
}

impl Shaper {
    pub fn new(rate: u32) -> Shaper {
        Shaper { equalizer: Equalizer::new(rate), effects: EffectsStage::new(rate) }
    }

    /// The next chunk follows nothing (a song begun, a seek): nothing left ringing.
    pub fn flush(&mut self) {
        self.equalizer.flush();
        self.effects.flush();
    }

    /// [frames], two channels side by side, through what is in force now.
    pub fn process(&mut self, frames: &mut [f32]) {
        self.equalizer.process(frames, &equalizer::curve());
        self.effects.process(frames, &effects::settings());
    }
}

/// The one switch at the top of the equalizer's page and the three tone controls beside it
/// (EffectsStore.Settings): the desktop has nothing to make the phone's bass boost, surround
/// and loudness with, Android's own effects, so their numbers are only kept, for the phone.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tone {
    pub enabled: bool,
    pub bass: i64,
    pub virtualizer: i64,
    pub loudness: i64,
}

impl Tone {
    pub fn of(body: &Value) -> Tone {
        let whole = |key: &str| body.get(key).and_then(Value::as_f64).map_or(0, |v| v as i64);
        Tone { enabled: body.get("enabled").and_then(Value::as_bool).unwrap_or(false), bass: whole("bass"), virtualizer: whole("virtualizer"), loudness: whole("loudness") }
    }
}

fn document(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// The equalizer as kept at [path] (effects.json): its switch and tone, and its bands under
/// `parametric`, flat where there are none.
pub fn read_equalizer(path: &Path) -> (Tone, Parametric) {
    let body = Value::Object(document(path));
    let parametric = body.get("parametric").filter(|p| p.is_object()).map(Parametric::of_json).unwrap_or_default();
    (Tone::of(&body), parametric)
}

/// Keeps [tone], and [parametric] where given, at [path]: each write changes only its own keys
/// of the whole document, so that what an older phone left there stays (EffectsStore.write).
/// The note about the phone's own equalizer has been seen once anything is changed.
pub fn write_equalizer(path: &Path, tone: Tone, parametric: Option<&Parametric>) -> std::io::Result<()> {
    let mut body = document(path);
    body.insert("enabled".into(), tone.enabled.into());
    body.insert("bass".into(), tone.bass.into());
    body.insert("virtualizer".into(), tone.virtualizer.into());
    body.insert("loudness".into(), tone.loudness.into());
    if let Some(parametric) = parametric {
        body.insert("parametric".into(), Parametric { notice: None, ..parametric.clone() }.json());
    }
    crate::places::write_whole(path, &Value::Object(body).to_string())
}

/// What the player shapes with, read from where it is kept and put in force: before anything
/// plays, so that the first chunk is already shaped.
pub fn load(equalizer_at: &Path, effects_at: &Path) {
    let (tone, parametric) = read_equalizer(equalizer_at);
    equalizer::publish(parametric.curve(tone.enabled));
    effects::publish(Effects::load(effects_at));
}

/// Where the sound's files are kept: the equalizer's, the effects', and loudness's switch.
pub struct Places<'a> {
    pub equalizer: &'a Path,
    pub effects: &'a Path,
    pub loudness: &'a Path,
}

/// A backup's sound brought in, as the phone's writeSound does on a replace: the effects as the
/// phone's fromMap reads them, the equalizer's switch and tone with its bands, preamp and kept
/// curves where the backup has them (an older phone's band levels are left out: they are the
/// phone's own bands and mean nothing here), and the loudness switch. Each part on its own, a
/// failure said and the rest still brought in.
pub fn restore(sound: &Value, places: &Places) {
    if let Some(given) = sound.get("effects").filter(|v| v.is_object())
        && let Err(error) = Effects::of(given).write(places.effects)
    {
        eprintln!("the backup's effects could not be put back: {error}");
    }
    if let Some(given) = sound.get("equalizer").filter(|v| v.is_object()) {
        let parametric = given.get("parametric").filter(|p| p.is_object()).map(Parametric::of_json);
        if let Err(error) = write_equalizer(places.equalizer, Tone::of(given), parametric.as_ref()) {
            eprintln!("the backup's equalizer could not be put back: {error}");
        }
    }
    if let Some(given) = sound.get("loudness").filter(|v| v.is_object()) {
        let enabled = given.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        if let Err(error) = loudness::write_enabled(places.loudness, enabled) {
            eprintln!("the backup's loudness could not be put back: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What an older phone left in the equalizer's file stays as each half is written, and a
    /// backup's sound comes in as the phone's writeSound brings it: its effects held, its bands
    /// without the phone's own, its loudness switch.
    #[test]
    fn keeps_the_sound_as_the_phone_does() {
        let folder = tempfile::tempdir().unwrap();
        let places = Places {
            equalizer: &folder.path().join("effects.json"),
            effects: &folder.path().join("audio-effects.json"),
            loudness: &folder.path().join("loudness.json"),
        };
        std::fs::write(places.equalizer, r#"{"preset":3,"bands":[300,0,0,0,200],"capabilities":{"count":5}}"#).unwrap();
        write_equalizer(places.equalizer, Tone { enabled: true, ..Tone::default() }, None).unwrap();
        let kept = document(places.equalizer);
        assert_eq!(kept["bands"], json!([300, 0, 0, 0, 200]));
        assert_eq!(read_equalizer(places.equalizer), (Tone { enabled: true, ..Tone::default() }, Parametric::default()));

        restore(
            &json!({
                "effects": { "width": 1.5, "voice": "robot" },
                "equalizer": {
                    "enabled": true, "bass": 300, "virtualizer": 0, "loudness": 0,
                    "parametric": { "bands": [{ "type": "highShelf", "frequencyHz": 8000, "gainDb": 4, "q": 0.7 }], "presets": [] },
                },
                "loudness": { "enabled": true },
                "transitions": { "enabled": true },
            }),
            &places,
        );
        let effects = Effects::load(places.effects);
        assert_eq!((effects.width, effects.voice.as_str(), effects.voice_mix), (1.5, "robot", 0.85));
        let (tone, parametric) = read_equalizer(places.equalizer);
        assert_eq!(tone, Tone { enabled: true, bass: 300, virtualizer: 0, loudness: 0 });
        assert_eq!(parametric.bands, built_in_air());
        assert!(loudness::enabled(places.loudness));
        assert_eq!(document(places.equalizer)["capabilities"], json!({ "count": 5 }));
    }

    fn built_in_air() -> Vec<equalizer::Band> {
        equalizer::built_in().into_iter().find(|p| p.name == "More air").unwrap().bands
    }
}

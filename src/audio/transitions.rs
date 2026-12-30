//! How one song gives way to the next, and how a pause, a seek and a pressed button sound: the
//! phone's TransitionSettings.kt and TransitionStore.kt, its defaults and ceilings, read from
//! the same document the phone keeps them in (transitions.json, the backup's sound.transitions).

use std::path::Path;

/// The phone's TransitionSettings, its defaults the phone's: only the crossfade has a length of
/// its own, and it is off until chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transitions {
    pub enabled: bool,
    /// A song ending and the next beginning: the crossfade.
    pub auto_ms: u64,
    /// Next or previous, pressed.
    pub manual_ms: u64,
    /// Pause and resume.
    pub pause_ms: u64,
    /// After a seek.
    pub seek_ms: u64,
    /// Songs of one album one after the other are left alone.
    pub skip_same_album: bool,
    /// Equal power keeps the loudness steady across an overlap; linear dips.
    pub equal_power: bool,
}

impl Default for Transitions {
    fn default() -> Transitions {
        Transitions {
            enabled: false,
            auto_ms: 2_500,
            manual_ms: 0,
            pause_ms: 0,
            seek_ms: 0,
            skip_same_album: false,
            equal_power: true,
        }
    }
}

/// Eight seconds at most (with the softer S of the fade curve).
pub const MAX_AUTO_MS: u64 = 8_000;
/// A pressed button has to answer.
pub const MAX_MANUAL_MS: u64 = 2_000;
pub const MAX_PAUSE_MS: u64 = 2_000;
pub const MAX_SEEK_MS: u64 = 1_000;
/// What a song has to have left over after its crossfade.
pub const MIN_BODY_MS: u64 = 5_000;

impl Transitions {
    /// The settings in [path], the phone's document; the defaults where it is missing or
    /// cannot be read, each value its default where it is missing, every length held inside
    /// its ceiling (TransitionStore.read).
    pub fn read(path: &Path) -> Transitions {
        std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).map_or_else(Transitions::default, |body| Transitions::of(&body))
    }

    /// Keeps these at [path] as the phone's TransitionStore.write keeps them: by way of a file
    /// beside it, so that a write cut short leaves the settings that were there.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        crate::places::write_whole(path, &self.json().to_string())
    }

    /// The settings as the phone's TransitionStore.toMap gives them, without the ceilings and the
    /// defaults it sends beside them: the document kept, and a backup's sound.transitions.
    pub fn json(&self) -> serde_json::Value {
        let held = self.held();
        serde_json::json!({
            "enabled": held.enabled,
            "autoMs": held.auto_ms,
            "manualMs": held.manual_ms,
            "pauseMs": held.pause_ms,
            "seekMs": held.seek_ms,
            "skipSameAlbum": held.skip_same_album,
            "equalPower": held.equal_power,
        })
    }

    /// The settings in a document written as the phone writes them.
    pub fn of(body: &serde_json::Value) -> Transitions {
        let fallback = Transitions::default();
        let flag = |key: &str, or: bool| body.get(key).and_then(serde_json::Value::as_bool).unwrap_or(or);
        // Lengths in milliseconds; a negative one is none, as the phone's coerceIn has it.
        let length = |key: &str, or: u64| body.get(key).and_then(serde_json::Value::as_f64).map_or(or, |ms| ms.max(0.) as u64);
        Transitions {
            enabled: flag("enabled", fallback.enabled),
            auto_ms: length("autoMs", fallback.auto_ms),
            manual_ms: length("manualMs", fallback.manual_ms),
            pause_ms: length("pauseMs", fallback.pause_ms),
            seek_ms: length("seekMs", fallback.seek_ms),
            skip_same_album: flag("skipSameAlbum", fallback.skip_same_album),
            equal_power: flag("equalPower", fallback.equal_power),
        }
        .held()
    }

    /// Back to how a fresh install has them, the switch left as it is: Reset to defaults on the
    /// Crossfade page, which puts back the settings and not whether they are used
    /// (TransitionStore.toMap's `defaults` leave out `enabled`).
    pub fn reset(self) -> Transitions {
        Transitions { enabled: self.enabled, ..Transitions::default() }
    }

    /// Every length inside its own ceiling.
    fn held(self) -> Transitions {
        Transitions {
            auto_ms: self.auto_ms.min(MAX_AUTO_MS),
            manual_ms: self.manual_ms.min(MAX_MANUAL_MS),
            pause_ms: self.pause_ms.min(MAX_PAUSE_MS),
            seek_ms: self.seek_ms.min(MAX_SEEK_MS),
            ..self
        }
    }

    /// The fade of a pause and a resume, of a seek, of a pressed button: its length, none when
    /// off.
    pub fn pause(&self) -> u64 {
        if self.enabled { self.pause_ms } else { 0 }
    }
    pub fn seek(&self) -> u64 {
        if self.enabled { self.seek_ms } else { 0 }
    }
    pub fn manual(&self) -> u64 {
        if self.enabled { self.manual_ms } else { 0 }
    }

    /// Where in a song of [duration_ms] the crossfade into the next, of [next_ms] (nought where not
    /// known), begins, or none for a
    /// handover that should not happen: the phone's crossfadeStartMs. None where the sleep timer
    /// stops the music at this song's end ([stops_here]: the next would begin early, under it),
    /// nor with [repeat_one], whose next is the song itself, joined to its start without a gap.
    #[allow(clippy::too_many_arguments, reason = "the phone's crossfadeStartMs is asked as much")]
    pub fn crossfade_start(
        &self,
        duration_ms: u64,
        next_ms: u64,
        has_next: bool,
        album: Option<&str>,
        next_album: Option<&str>,
        repeat_one: bool,
        stops_here: bool,
    ) -> Option<u64> {
        if !self.enabled || self.auto_ms == 0 || !has_next || stops_here || repeat_one || duration_ms == 0 {
            return None;
        }
        if self.skip_same_album && same_album(album, next_album) {
            return None;
        }
        let fade = self.auto_ms.min(MAX_AUTO_MS);
        // The next as well: one shorter than the overlap runs out in the middle of it.
        let short = |ms: u64| ms < fade + MIN_BODY_MS;
        if short(duration_ms) || (next_ms > 0 && short(next_ms)) {
            return None;
        }
        Some(duration_ms - fade)
    }
}

/// Two songs are of one album when both say so and say the same, case and the space around
/// aside; a missing album is not a match.
fn same_album(first: Option<&str>, second: Option<&str>) -> bool {
    let left = first.unwrap_or("").trim();
    let right = second.unwrap_or("").trim();
    !left.is_empty() && !right.is_empty() && left.to_lowercase() == right.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_phones_document() {
        assert_eq!(Transitions::read(Path::new("/nowhere/transitions.json")), Transitions::default());
        let read = Transitions::of(&json!({
            "enabled": true, "autoMs": 12000, "manualMs": 300, "pauseMs": -5, "seekMs": 400.0,
            "equalPower": false
        }));
        assert_eq!(
            read,
            Transitions {
                enabled: true,
                auto_ms: MAX_AUTO_MS,
                manual_ms: 300,
                pause_ms: 0,
                seek_ms: 400,
                skip_same_album: false,
                equal_power: false
            }
        );
        // Off, nothing fades whatever the lengths.
        let off = Transitions { enabled: false, pause_ms: 500, ..read };
        assert_eq!((off.pause(), off.seek(), off.manual()), (0, 0, 0));
    }

    /// What is written is read back the same, every length held inside its ceiling on the way.
    #[test]
    fn keeps_and_reads_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("transitions.json");
        let chosen = Transitions { enabled: true, auto_ms: 4_300, manual_ms: 150, pause_ms: 2_000, seek_ms: 50, skip_same_album: true, equal_power: false };
        chosen.write(&file).unwrap();
        assert_eq!(Transitions::read(&file), chosen);
        Transitions { seek_ms: 5_000, ..chosen }.write(&file).unwrap();
        assert_eq!(Transitions::read(&file), Transitions { seek_ms: MAX_SEEK_MS, ..chosen });
        assert!(!folder.path().join("transitions.json.part").exists(), "nothing left beside it");
    }

    /// The phone's rules for where a crossfade begins, or that it does not.
    #[test]
    fn books_as_the_phone_does() {
        let on = Transitions { enabled: true, ..Transitions::default() };
        assert_eq!(Transitions::default().crossfade_start(200_000, 200_000, true, None, None, false, false), None);
        assert_eq!(on.crossfade_start(200_000, 200_000, true, None, None, false, false), Some(197_500));
        assert_eq!(on.crossfade_start(200_000, 200_000, false, None, None, false, false), None);
        assert_eq!(on.crossfade_start(0, 200_000, true, None, None, false, false), None);
        // Too short to have five seconds left over.
        assert_eq!(on.crossfade_start(7_499, 200_000, true, None, None, false, false), None);
        assert_eq!(on.crossfade_start(7_500, 200_000, true, None, None, false, false), Some(5_000));
        assert_eq!(on.crossfade_start(200_000, 7_499, true, None, None, false, false), None, "the next too short");
        assert_eq!(on.crossfade_start(200_000, 0, true, None, None, false, false), Some(197_500), "its length not known");
        let albums = Transitions { skip_same_album: true, ..on };
        assert_eq!(albums.crossfade_start(200_000, 200_000, true, Some("Rumours "), Some("rumours"), false, false), None);
        assert_eq!(albums.crossfade_start(200_000, 200_000, true, None, None, false, false), Some(197_500));
        assert_eq!(on.crossfade_start(200_000, 200_000, true, Some("A"), Some("A"), false, false), Some(197_500));
        // The next of a song on repeat one is itself; the sleep timer's last song is left whole.
        assert_eq!(on.crossfade_start(200_000, 200_000, true, None, None, true, false), None);
        assert_eq!(on.crossfade_start(200_000, 200_000, true, None, None, false, true), None);
    }
}

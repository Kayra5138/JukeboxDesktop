//! How fast a tape is played (src/lib/tapes/speed.ts): each book or show at its own speed, kept
//! by its folder under the phone's setting `tapes:speeds` in the shared database, since a voice
//! that is quick in one is slow in another; and the music at its own, which a tape never
//! changes. A tape is played at its speed with its voice at its own pitch (audio/sonic.rs, as
//! the phone's Tapes.applySpeed asks of ExoPlayer).

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};

/// The speeds the tape player's button goes round, in order (TAPE_SPEEDS).
pub const TAPE_SPEEDS: [f64; 6] = [0.8, 1., 1.2, 1.5, 1.75, 2.];

/// The phone's setting the speeds are kept under (SETTINGS.tapeSpeeds).
const SETTING: &str = "tapes:speeds";

/// The speed after [speed] on the button: the next one up, round to the slowest after the
/// fastest (nextTapeSpeed).
pub fn next_tape_speed(speed: f64) -> f64 {
    TAPE_SPEEDS.into_iter().find(|&step| step > speed + 0.001).unwrap_or(TAPE_SPEEDS[0])
}

/// What a tape's speed is kept under: its folder, which is its book or its show, without the
/// slashes at its end; its id where it has none (tapeKeyOf).
pub fn tape_key_of(folder: &str, id: &str) -> String {
    let folder = folder.trim_end_matches('/');
    if folder.is_empty() { id.to_string() } else { folder.to_string() }
}

/// A speed as the tape's button shows it: `1×`, `1.2×`, `1.75×` (speedLabel).
pub fn speed_label(speed: f64) -> String {
    let rounded = (speed * 100.).round() / 100.;
    format!("{rounded}×")
}

fn speeds(shared: &Connection) -> Map<String, Value> {
    let kept: Option<String> =
        shared.query_row("SELECT value FROM settings WHERE key = ?1", [SETTING], |row| row.get(0)).optional().ok().flatten();
    match kept.and_then(|text| serde_json::from_str(&text).ok()) {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    }
}

/// [key]'s speed: one for anything not chosen or not making sense (tapeSpeedOf).
pub fn tape_speed_of(shared: &Connection, key: &str) -> f64 {
    speeds(shared).get(key).and_then(Value::as_f64).filter(|speed| (0.5..=3.).contains(speed)).unwrap_or(1.)
}

pub fn set_tape_speed(shared: &Connection, key: &str, speed: f64) {
    let mut all = speeds(shared);
    all.insert(key.to_string(), serde_json::Number::from_f64(speed).map_or(Value::Null, Value::Number));
    let value = Value::Object(all).to_string();
    let _ = shared.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![SETTING, value],
    );
    // The speeds are of the group What plays, which goes to the paired phone (src/sync).
    crate::sync::setting_changed(shared, SETTING, &value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_keeps_speeds_as_the_phone_does() {
        assert_eq!(next_tape_speed(1.), 1.2);
        assert_eq!(next_tape_speed(1.75), 2.);
        assert_eq!(next_tape_speed(2.), 0.8);
        assert_eq!(next_tape_speed(1.3), 1.5);
        assert_eq!(tape_key_of("Music/Jukebox/Tapes/Test Book/", "x"), "Music/Jukebox/Tapes/Test Book");
        assert_eq!(tape_key_of("", "x"), "x");
        assert_eq!((speed_label(1.), speed_label(1.2), speed_label(1.75)), ("1×".into(), "1.2×".into(), "1.75×".into()));
        let shared = Connection::open_in_memory().unwrap();
        shared.execute("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)", []).unwrap();
        shared
            .execute("INSERT INTO settings VALUES ('tapes:speeds', '{\"Music/Jukebox/Tapes/Test Book\":1.5,\"odd\":9}')", [])
            .unwrap();
        assert_eq!(tape_speed_of(&shared, "Music/Jukebox/Tapes/Test Book"), 1.5);
        assert_eq!(tape_speed_of(&shared, "odd"), 1.);
        assert_eq!(tape_speed_of(&shared, "none"), 1.);
        set_tape_speed(&shared, "none", 0.8);
        assert_eq!(tape_speed_of(&shared, "none"), 0.8);
        assert_eq!(tape_speed_of(&shared, "Music/Jukebox/Tapes/Test Book"), 1.5);
    }
}

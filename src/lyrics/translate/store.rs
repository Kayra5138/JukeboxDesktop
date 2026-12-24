//! Translations already made, in the shared database's `lyric_translations` as the phone keeps
//! them (db/translations.ts): one row for each song and target, its lines as JSON, one for every
//! line of the words, blanks too. A backup carries them both ways, so a song the phone translated
//! shows its translation here at once.

use rusqlite::{Connection, OptionalExtension, params};

/// A translation kept (StoredTranslation).
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub lines: Vec<String>,
    /// The language it was put out of, as far as could be told.
    pub source: Option<String>,
}

/// The translation of [track] into [target], if one is kept that has exactly [count] lines: one
/// of any other length was made against other words and would pair every line with the wrong
/// moment (readTranslation).
pub fn read(db: &Connection, track: &str, target: &str, count: usize) -> Option<Stored> {
    let (lines, source): (String, Option<String>) = db
        .query_row("SELECT lines, source FROM lyric_translations WHERE track_id = ? AND target = ?", [track, target], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
        .ok()
        .flatten()?;
    let lines: Vec<String> = serde_json::from_str(&lines).ok()?;
    (lines.len() == count).then_some(Stored { lines, source })
}

/// Keeps [translation] as the one of [track] into [target] (writeTranslation).
pub fn write(db: &Connection, track: &str, target: &str, translation: &Stored, at: i64) -> rusqlite::Result<()> {
    let lines = serde_json::to_string(&translation.lines).unwrap_or_else(|_| "[]".into());
    db.execute(
        "INSERT OR REPLACE INTO lyric_translations (track_id, target, source, lines, translated_at) VALUES (?, ?, ?, ?, ?)",
        params![track, target, translation.source, lines, at],
    )
    .map(|_| ())
}

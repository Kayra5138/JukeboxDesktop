//! A song's words as the shared database keeps them, in `track_lyrics`: the phone's
//! src/lib/db/lyrics.ts, statement for statement, so that what one side stores the other reads
//! as its own. Words somebody chose are never written over; a shift kept stays with its words.

use rusqlite::{Connection, OptionalExtension, params};

use super::local::{Found, Lyrics, Source, lrc_offset_ms, same_words};

/// What is stored for a song (StoredLyrics).
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub lyrics: Lyrics,
    pub fetched_at: i64,
    pub source: Source,
    /// Milliseconds to shift every time by; later is positive.
    pub offset_ms: i64,
}

/// How long a song is left alone after LRCLIB had nothing for it: a month (RETRY_MISS_AFTER_MS).
const RETRY_MISS_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// How long after LRCLIB could not be reached: an hour (RETRY_UNREACHABLE_AFTER_MS). Not an
/// answer about the song, so not trusted for a month as a miss is.
const RETRY_UNREACHABLE_AFTER_MS: i64 = 60 * 60 * 1000;

/// The words stored for [track], none where there are none (readLyrics).
pub fn read(db: &Connection, track: &str) -> rusqlite::Result<Option<Stored>> {
    db.query_row(
        "SELECT plain, synced, fetched_at, source, offset_ms FROM track_lyrics
         WHERE track_id = ? AND (plain IS NOT NULL OR synced IS NOT NULL)",
        [track],
        |row| {
            Ok(Stored {
                lyrics: Lyrics { plain: row.get(0)?, synced: row.get(1)? },
                fetched_at: row.get(2)?,
                source: Source::of(row.get::<_, Option<String>>(3)?.as_deref()),
                offset_ms: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        },
    )
    .optional()
}

/// Forgets the renderings of words that are about to change (dropTranslations).
fn drop_translations(db: &Connection, track: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM lyric_translations WHERE track_id = ?", [track]).map(|_| ())
}

/// Throws away what is stored, so the song is asked about as if new (clearLyrics).
pub fn clear(db: &Connection, track: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM track_lyrics WHERE track_id = ?", [track])?;
    drop_translations(&tx, track)?;
    tx.commit()
}

/// Stores words read from the computer in place of what was there (writeLocalLyrics): the
/// shift and translations stay where only the place changed, the words the same; new words
/// start at the shift their `.lrc` asks for.
pub fn write_local(db: &Connection, track: &str, found: &Found, at: i64) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let before = read(&tx, track)?;
    let same = before.as_ref().is_some_and(|before| same_words(&before.lyrics, &found.lyrics));
    let offset = match (&before, same) {
        (Some(before), true) => before.offset_ms,
        _ => lrc_offset_ms(found.lyrics.synced.as_deref().unwrap_or_default()),
    };
    tx.execute(
        "INSERT OR REPLACE INTO track_lyrics (track_id, plain, synced, fetched_at, unreachable_at, source, offset_ms)
         VALUES (?, ?, ?, ?, NULL, ?, ?)",
        params![track, found.lyrics.plain, found.lyrics.synced, at, found.source.column(), offset],
    )?;
    if !same {
        drop_translations(&tx, track)?;
    }
    tx.commit()
}

/// Whether somebody chose these words, so that no lookup replaces them (isManual): asked before
/// fetching, so that nothing is fetched only to be thrown away.
pub fn is_manual(db: &Connection, track: &str) -> rusqlite::Result<bool> {
    let source: Option<Option<String>> =
        db.query_row("SELECT source FROM track_lyrics WHERE track_id = ?", [track], |row| row.get(0)).optional()?;
    Ok(source.flatten().as_deref() == Some("manual"))
}

/// Words a person chose or typed, kept so that no lookup undoes them (writeManualLyrics): the
/// shift already set stays, the renderings of the old words go. None of either kind is a choice
/// too, words taken away, which no lookup brings back.
pub fn write_manual(db: &Connection, track: &str, lyrics: &Lyrics, at: i64) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO track_lyrics (track_id, plain, synced, fetched_at, source, offset_ms)
         VALUES (?, ?, ?, ?, 'manual', COALESCE((SELECT offset_ms FROM track_lyrics WHERE track_id = ?), 0))
         ON CONFLICT(track_id) DO UPDATE SET
           plain = excluded.plain,
           synced = excluded.synced,
           fetched_at = excluded.fetched_at,
           source = 'manual',
           unreachable_at = NULL",
        params![track, lyrics.plain, lyrics.synced, at, track],
    )?;
    drop_translations(&tx, track)?;
    tx.commit()
}

/// How far the timings are shifted, in milliseconds, later positive (writeLyricsOffset); nothing
/// where nothing is stored.
pub fn write_offset(db: &Connection, track: &str, offset_ms: i64) -> rusqlite::Result<()> {
    db.execute("UPDATE track_lyrics SET offset_ms = ? WHERE track_id = ?", params![offset_ms, track]).map(|_| ())
}

/// A lookup's answer, a miss as well, so the same empty answer is not asked for again
/// (writeLyrics); never over words somebody chose.
pub fn write_lookup(db: &Connection, track: &str, lyrics: Option<&Lyrics>, at: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO track_lyrics (track_id, plain, synced, fetched_at, unreachable_at)
         VALUES (?, ?, ?, ?, NULL)
         ON CONFLICT(track_id) DO UPDATE SET
           plain = excluded.plain,
           synced = excluded.synced,
           fetched_at = excluded.fetched_at,
           unreachable_at = NULL,
           source = NULL,
           offset_ms = 0
         WHERE track_lyrics.source IS NOT 'manual'",
        params![track, lyrics.and_then(|l| l.plain.as_deref()), lyrics.and_then(|l| l.synced.as_deref()), at],
    )
    .map(|_| ())
}

/// That LRCLIB could not be reached, not as an answer (writeLyricsUnreachable): a row made only
/// for this keeps `fetched_at` at nought, so it does not start a month's miss.
pub fn write_unreachable(db: &Connection, track: &str, at: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO track_lyrics (track_id, plain, synced, fetched_at, unreachable_at)
         VALUES (?, NULL, NULL, 0, ?)
         ON CONFLICT(track_id) DO UPDATE SET unreachable_at = excluded.unreachable_at",
        params![track, at],
    )
    .map(|_| ())
}

/// Whether LRCLIB is to be asked about [track] now: not while an earlier answer, words or a
/// miss, is still good (shouldFetch).
pub fn should_fetch(db: &Connection, track: &str, now: i64) -> rusqlite::Result<bool> {
    let row = db
        .query_row(
            "SELECT (plain IS NOT NULL OR synced IS NOT NULL) AS found, fetched_at, unreachable_at
             FROM track_lyrics WHERE track_id = ?",
            [track],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<i64>>(2)?)),
        )
        .optional()?;
    let Some((found, fetched_at, unreachable_at)) = row else { return Ok(true) };
    if found {
        return Ok(false);
    }
    if unreachable_at.is_some_and(|at| now - at < RETRY_UNREACHABLE_AFTER_MS) {
        return Ok(false);
    }
    Ok(now - fetched_at > RETRY_MISS_AFTER_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        db
    }

    fn words(synced: &str) -> Lyrics {
        Lyrics { plain: None, synced: Some(synced.into()) }
    }

    fn manual(db: &Connection, track: &str) {
        db.execute(
            "INSERT INTO track_lyrics (track_id, plain, fetched_at, source, offset_ms) VALUES (?, 'mine', 1, 'manual', 300)",
            [track],
        )
        .unwrap();
    }

    /// The phone's own steps on its own database, the rows after each (data/lyrics-edits.json):
    /// words chosen, typed and taken away, shifted, looked up over, read and given back.
    #[test]
    fn keeps_choices_and_shifts_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/lyrics-edits.json")).unwrap();
        let db = database();
        let lyrics_of = |v: &serde_json::Value| Lyrics {
            plain: v["plain"].as_str().map(String::from),
            synced: v["synced"].as_str().map(String::from),
        };
        // JavaScript's Math.round of a moment or a shift, as the phone's statements are given it.
        let whole = |v: &serde_json::Value| crate::text::js_round(v.as_f64().unwrap()) as i64;
        for (at, step) in data["steps"].as_array().unwrap().iter().enumerate() {
            let args = step["args"].as_array().unwrap();
            let track = args[0].as_str().unwrap_or_default();
            let answer = match step["op"].as_str().unwrap() {
                "sql" => db.execute(track, []).map(|_| serde_json::Value::Null).unwrap(),
                "lookup" => write_lookup(&db, track, Some(&lyrics_of(&args[1])), whole(&args[2])).map(|_| serde_json::Value::Null).unwrap(),
                "manual" => write_manual(&db, track, &lyrics_of(&args[1]), whole(&args[2])).map(|_| serde_json::Value::Null).unwrap(),
                "offset" => write_offset(&db, track, whole(&args[1])).map(|_| serde_json::Value::Null).unwrap(),
                "clear" => clear(&db, track).map(|_| serde_json::Value::Null).unwrap(),
                "isManual" => serde_json::Value::Bool(is_manual(&db, track).unwrap()),
                "read" => read(&db, track).unwrap().map_or(serde_json::Value::Null, |stored| {
                    serde_json::json!({
                        "plain": stored.lyrics.plain,
                        "synced": stored.lyrics.synced,
                        "fetchedAt": stored.fetched_at,
                        "source": stored.source.column().unwrap_or("lookup"),
                        "offsetMs": stored.offset_ms,
                    })
                }),
                other => panic!("no step {other}"),
            };
            assert_eq!(answer, step["answer"], "step {at}");
            let mut rows = db
                .prepare("SELECT track_id, plain, synced, fetched_at, unreachable_at, source, offset_ms FROM track_lyrics ORDER BY track_id")
                .unwrap();
            let rows: Vec<serde_json::Value> = rows
                .query_map([], |row| {
                    Ok(serde_json::json!({
                        "track_id": row.get::<_, String>(0)?,
                        "plain": row.get::<_, Option<String>>(1)?,
                        "synced": row.get::<_, Option<String>>(2)?,
                        "fetched_at": row.get::<_, i64>(3)?,
                        "unreachable_at": row.get::<_, Option<i64>>(4)?,
                        "source": row.get::<_, Option<String>>(5)?,
                        "offset_ms": row.get::<_, Option<i64>>(6)?,
                    }))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(serde_json::Value::Array(rows), step["lyrics"], "the words after step {at}");
            let mut kept = db.prepare("SELECT track_id, target FROM lyric_translations ORDER BY track_id, target").unwrap();
            let kept: Vec<serde_json::Value> = kept
                .query_map([], |row| Ok(serde_json::json!({ "track_id": row.get::<_, String>(0)?, "target": row.get::<_, String>(1)? })))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(serde_json::Value::Array(kept), step["translations"], "the renderings after step {at}");
        }
    }

    #[test]
    fn a_lookup_never_writes_over_words_somebody_chose() {
        let db = database();
        manual(&db, "t");
        write_lookup(&db, "t", Some(&words("[00:01.00]theirs")), 5).unwrap();
        write_lookup(&db, "t", None, 6).unwrap();
        let kept = read(&db, "t").unwrap().unwrap();
        assert_eq!((kept.lyrics.plain.as_deref(), kept.source, kept.offset_ms), (Some("mine"), Source::Manual, 300));
    }

    #[test]
    fn a_lookup_starts_its_words_afresh() {
        let db = database();
        write_local(&db, "t", &Found { lyrics: words("[offset:+500]\n[00:01.00]a"), source: Source::Lrc }, 1).unwrap();
        assert_eq!(read(&db, "t").unwrap().unwrap().offset_ms, -500);
        write_lookup(&db, "t", Some(&words("[00:01.00]b")), 2).unwrap();
        let stored = read(&db, "t").unwrap().unwrap();
        assert_eq!((stored.source, stored.offset_ms, stored.fetched_at), (Source::Lookup, 0, 2));
    }

    #[test]
    fn the_same_words_found_elsewhere_keep_their_shift() {
        let db = database();
        let found = Found { lyrics: words("[00:01.00]a"), source: Source::File };
        write_local(&db, "t", &found, 1).unwrap();
        db.execute("UPDATE track_lyrics SET offset_ms = 250 WHERE track_id = 't'", []).unwrap();
        db.execute("INSERT INTO lyric_translations VALUES ('t', 'tr', NULL, '[]', 1)", []).unwrap();
        write_local(&db, "t", &Found { source: Source::Lrc, ..found }, 2).unwrap();
        let stored = read(&db, "t").unwrap().unwrap();
        assert_eq!((stored.source, stored.offset_ms), (Source::Lrc, 250));
        let translations: i64 = db.query_row("SELECT count(*) FROM lyric_translations", [], |r| r.get(0)).unwrap();
        assert_eq!(translations, 1);
        write_local(&db, "t", &Found { lyrics: words("[00:02.00]other"), source: Source::Lrc }, 3).unwrap();
        assert_eq!(read(&db, "t").unwrap().unwrap().offset_ms, 0);
        let translations: i64 = db.query_row("SELECT count(*) FROM lyric_translations", [], |r| r.get(0)).unwrap();
        assert_eq!(translations, 0);
    }

    #[test]
    fn asks_again_after_a_month_for_a_miss_and_an_hour_for_no_answer() {
        let db = database();
        let day = 24 * 60 * 60 * 1000;
        assert!(should_fetch(&db, "t", 100 * day).unwrap());
        write_lookup(&db, "t", None, 100 * day).unwrap();
        assert!(!should_fetch(&db, "t", 129 * day).unwrap());
        assert!(should_fetch(&db, "t", 131 * day).unwrap());
        write_unreachable(&db, "u", 100 * day).unwrap();
        assert!(!should_fetch(&db, "u", 100 * day + 59 * 60 * 1000).unwrap());
        assert!(should_fetch(&db, "u", 100 * day + 61 * 60 * 1000).unwrap());
        assert_eq!(read(&db, "u").unwrap(), None);
        write_lookup(&db, "w", Some(&words("[00:01.00]a")), 1).unwrap();
        assert!(!should_fetch(&db, "w", 1000 * day).unwrap());
        clear(&db, "w").unwrap();
        assert!(should_fetch(&db, "w", 1000 * day).unwrap());
    }
}

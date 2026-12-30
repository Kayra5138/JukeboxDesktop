//! Reading the tables out of the database and putting a set of them back (store.ts on the
//! phone): written against the shared database itself, so that what is tested is that rows
//! survive the round trip.

use std::collections::BTreeMap;

use rusqlite::Connection;
use rusqlite::types::ValueRef;

use super::format::{Cell, Kind, Row, TABLES, Tables, carried, columns, stays_through_replace};

/// The order rows are read in, which is also the order they are written back (ORDER): a listen
/// put back in the order it happened gets a row number that still says so.
fn order(table: &str) -> &'static str {
    match table {
        "discover_exclusions" => "id",
        "plays" | "skips" => "started_at, id",
        "track_metadata" | "track_lyrics" | "song_trims" => "track_id",
        "track_tags" => "track_id, position",
        "lyric_translations" => "track_id, target",
        "playlists" => "id",
        "playlist_tracks" => "playlist_id, position",
        "podcasts" => "subscribed_at, feed_url",
        "tape_marks" => "track_id, position_sec, id",
        "set_aside" => "kind, key",
        _ => "rowid",
    }
}

/// A cell as SQLite gives it, as the kind the format says the column is.
fn cell_of(value: ValueRef<'_>, kind: Kind) -> Cell {
    match (value, kind) {
        (ValueRef::Null, _) => Cell::Null,
        (ValueRef::Integer(n), Kind::Real) => Cell::Real(n as f64),
        (ValueRef::Integer(n), Kind::Text) => Cell::Text(n.to_string()),
        (ValueRef::Integer(n), Kind::Int) => Cell::Int(n),
        (ValueRef::Real(n), Kind::Text) => Cell::Text(Cell::Real(n).js()),
        (ValueRef::Real(n), _) => Cell::Real(n),
        (ValueRef::Text(text) | ValueRef::Blob(text), _) => Cell::Text(String::from_utf8_lossy(text).into_owned()),
    }
}

/// Every table of the format as the database holds it (readTables). The listens and skips
/// carry the numbers SQLite gave them, for a merge to leave them under.
pub fn read_tables(database: &Connection) -> rusqlite::Result<Tables> {
    let mut tables = Tables::empty();
    for (name, columns) in TABLES {
        let numbered = matches!(*name, "plays" | "skips");
        let names: Vec<&str> = columns.iter().map(|c| c.name).collect();
        let sql = format!(
            "SELECT {}{} FROM {name} ORDER BY {}",
            names.join(", "),
            if numbered { ", id" } else { "" },
            order(name)
        );
        let mut query = database.prepare(&sql)?;
        let rows = query.query_map([], |found| {
            let mut row = Row::default();
            for (at, column) in columns.iter().enumerate() {
                row.cells.push((column.name, cell_of(found.get_ref(at)?, column.kind)));
            }
            if numbered {
                row.row_id = found.get(columns.len())?;
            }
            Ok(row)
        })?;
        *tables.of_mut(name) = rows.collect::<rusqlite::Result<_>>()?;
    }
    Ok(tables)
}

/// The settings that travel (readSettings).
pub fn read_settings(database: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut query = database.prepare("SELECT key, value FROM settings")?;
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let mut settings = BTreeMap::new();
    for row in rows {
        let (key, value) = row?;
        if carried(&key) {
            settings.insert(key, value);
        }
    }
    Ok(settings)
}

/// Whether there is anything here an import could overwrite (holdsAnything): asked so that a
/// database with nothing in it is not merged into, but simply given the backup.
pub fn holds_anything(database: &Connection) -> rusqlite::Result<bool> {
    for name in ["plays", "skips", "playlists", "track_metadata", "track_tags", "track_lyrics", "podcasts", "tape_marks"] {
        let found: bool = database.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {name})"), [], |row| row.get(0))?;
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Merging or replacing: the one thing it decides here is the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Merge,
    Replace,
}

/// Makes the database hold exactly [tables], and brings the settings in (restore). The caller
/// holds the transaction: all of it lands or none of it does.
///
/// Merging ([merged] true): the listens and skips already here (those with a row number) stay
/// where they are under their numbers, and only what the backup adds is written; so does the
/// record of which ListenBrainz has had, which replacing clears, its numbers now meaning other
/// listens. Replacing takes the backup's settings and clears the rest but where the music is and
/// the account connected; merging only adds settings it had no value for.
pub fn restore(
    database: &Connection,
    tables: &Tables,
    settings: &BTreeMap<String, String>,
    mode: Mode,
    merged: bool,
) -> rusqlite::Result<()> {
    for (name, columns_of) in TABLES {
        let keeping = merged && matches!(*name, "plays" | "skips");
        if !keeping {
            database.execute(&format!("DELETE FROM {name}"), [])?;
        }
        let names: Vec<&str> = columns_of.iter().map(|c| c.name).collect();
        let sql = format!(
            "INSERT INTO {name} ({}) VALUES ({})",
            names.join(", "),
            names.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
        );
        let mut statement = database.prepare(&sql)?;
        for row in tables.of(name) {
            if keeping && row.row_id.is_some() {
                continue;
            }
            let values: Vec<&Cell> = columns(name).iter().map(|c| row.get(c.name)).collect();
            statement.execute(rusqlite::params_from_iter(values))?;
        }
    }

    if !merged {
        database.execute("DELETE FROM listenbrainz_listens", [])?;
    }

    if mode == Mode::Replace {
        let keys: Vec<String> = database
            .prepare("SELECT key FROM settings")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for key in keys.iter().filter(|key| !stays_through_replace(key)) {
            database.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        }
    }
    let sql = match mode {
        Mode::Replace => "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
        Mode::Merge => "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
    };
    for (key, value) in settings.iter().filter(|(key, _)| carried(key)) {
        database.execute(sql, [key, value])?;
    }
    Ok(())
}

//! Moving a song's history onto another song (the phone's identity/store.ts `readdress`, which
//! its `mergeSongs` runs): what the copies' page does to each copy it deletes, so that the copy
//! that goes takes nothing with it but the file. Its listens and skips, its places in lists and
//! the covers it gave a list, its details, tags, words and their translations, a record's cover
//! given to it, a tape's marks and time heard, and its being set aside, all under the id kept;
//! where both songs had one of what a song has one of, the better is kept by the backup's own
//! rules (join_songs).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use rusqlite::Connection;
use rusqlite::types::ValueRef;

use crate::backup::{Cell, Row, Tables, join_songs};

/// The tables with one row, or one set of rows, to a song (PER_SONG).
const PER_SONG: [&str; 4] = ["track_metadata", "track_tags", "track_lyrics", "lyric_translations"];

/// The tables whose rows are moved where they lie, by the column that names the song.
const IN_PLACE: [(&str, &str); 8] = [
    ("plays", "track_id"),
    ("skips", "track_id"),
    ("playlist_tracks", "track_id"),
    ("playlists", "cover_track_id"),
    ("shared_covers", "track_id"),
    // The part of it that is played.
    ("song_trims", "track_id"),
    // A tape's marks go with it to its new name, and the time it was listened to, which the
    // recap counts. Where it was left is the player's, and stays with the old.
    ("tape_marks", "track_id"),
    ("tape_listens", "track_id"),
];

/// A name no file has, for a song's things while they are between two ids.
fn between(id: &str) -> String {
    format!("moving:{id}")
}

/// A column's name as a row keeps it: the backup's rows name their columns for good, and a
/// table read whole has columns the backup does not carry, which are this song's all the same.
fn column_name(name: &str) -> &'static str {
    static NAMES: LazyLock<Mutex<Vec<&'static str>>> = LazyLock::new(|| Mutex::new(Vec::new()));
    let mut names = NAMES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(known) = names.iter().find(|known| **known == name) {
        return known;
    }
    let kept: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.push(kept);
    kept
}

fn cell_of(value: ValueRef<'_>) -> Cell {
    match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(n) => Cell::Int(n),
        ValueRef::Real(n) => Cell::Real(n),
        ValueRef::Text(text) | ValueRef::Blob(text) => Cell::Text(String::from_utf8_lossy(text).into_owned()),
    }
}

/// Every row of [table] whose [column] is one of [ids], every column of it.
fn rows_of(db: &Connection, table: &str, column: &str, ids: &[String]) -> rusqlite::Result<Vec<Row>> {
    let marks = vec!["?"; ids.len()].join(", ");
    let mut query = db.prepare(&format!("SELECT * FROM {table} WHERE {column} IN ({marks})"))?;
    let names: Vec<&'static str> = query.column_names().into_iter().map(column_name).collect();
    let rows = query.query_map(rusqlite::params_from_iter(ids), |found| {
        let mut row = Row::default();
        for (at, name) in names.iter().enumerate() {
            row.cells.push((name, cell_of(found.get_ref(at)?)));
        }
        Ok(row)
    })?;
    rows.collect()
}

/// Which of [ids] the column holds.
fn held(db: &Connection, table: &str, column: &str, ids: &[String]) -> rusqlite::Result<Vec<String>> {
    let marks = vec!["?"; ids.len()].join(", ");
    let mut query = db.prepare(&format!("SELECT DISTINCT {column} FROM {table} WHERE {column} IN ({marks})"))?;
    let rows = query.query_map(rusqlite::params_from_iter(ids), |row| row.get(0))?;
    rows.collect()
}

/// Moves everything filed under each `from` to its `to` (readdress), inside the caller's
/// transaction. [stays] says whether a `from`'s file is still in the library, where what was
/// written down of where it is stays; whatever else was being wondered about it goes, but what
/// somebody said is two songs.
pub fn readdress(db: &Connection, moves: &[(String, String)], stays: impl Fn(&str) -> bool) -> rusqlite::Result<()> {
    let mut to: HashMap<&str, &str> = HashMap::new();
    let mut froms: Vec<String> = Vec::new();
    for (from, onto) in moves {
        if from != onto {
            if to.insert(from, onto).is_none() {
                froms.push(from.clone());
            }
        }
    }
    if to.is_empty() {
        return Ok(());
    }
    let mut touched: Vec<String> = froms.clone();
    for (from, _) in moves {
        if let Some(onto) = to.get(from.as_str()).filter(|onto| !touched.iter().any(|t| t == *onto)) {
            touched.push(onto.to_string());
        }
    }

    let mut here = Tables::empty();
    let mut there = Tables::empty();
    for name in PER_SONG {
        let rows = rows_of(db, name, "track_id", &touched)?;
        if !rows.iter().any(|row| row.text("track_id").is_some_and(|id| to.contains_key(id))) {
            continue;
        }
        for row in rows {
            match row.text("track_id").and_then(|id| to.get(id)) {
                Some(onto) => there.of_mut(name).push(row.with("track_id", Cell::Text(onto.to_string()))),
                None => here.of_mut(name).push(row),
            }
        }
        let marks = vec!["?"; touched.len()].join(", ");
        db.execute(&format!("DELETE FROM {name} WHERE track_id IN ({marks})"), rusqlite::params_from_iter(&touched))?;
    }
    let joined = join_songs(&here, &there);
    for name in PER_SONG {
        for row in joined.of(name) {
            // Every column the row came with, not only the ones a backup carries.
            let columns: Vec<&str> = row.cells.iter().map(|(column, _)| *column).collect();
            let marks = vec!["?"; columns.len()].join(", ");
            db.execute(
                &format!("INSERT INTO {name} ({}) VALUES ({marks})", columns.join(", ")),
                rusqlite::params_from_iter(row.cells.iter().map(|(_, cell)| cell)),
            )?;
        }
    }

    // Listens, lists and covers are moved where they lie, in two steps: first out to a name
    // nothing else has, and only then in.
    let mut lists: Vec<i64> = Vec::new();
    for (table, column) in IN_PLACE {
        let moving = held(db, table, column, &froms)?;
        if moving.is_empty() {
            continue;
        }
        let marks = vec!["?"; moving.len()].join(", ");
        db.execute(
            &format!("UPDATE {table} SET {column} = 'moving:' || {column} WHERE {column} IN ({marks})"),
            rusqlite::params_from_iter(&moving),
        )?;
        for from in &moving {
            let onto = to[from.as_str()];
            match table {
                // A cover the record gave the song goes with it, and its trim, unless the new id
                // was given one of its own already, which stays.
                "shared_covers" | "song_trims" => {
                    db.execute(&format!("UPDATE OR IGNORE {table} SET track_id = ? WHERE track_id = ?"), [onto, &between(from)])?;
                    db.execute(&format!("DELETE FROM {table} WHERE track_id = ?"), [between(from)])?;
                }
                "playlist_tracks" => {
                    let mut query = db.prepare("SELECT playlist_id FROM playlist_tracks WHERE track_id = ?")?;
                    for id in query.query_map([between(from)], |row| row.get::<_, i64>(0))? {
                        let id = id?;
                        if !lists.contains(&id) {
                            lists.push(id);
                        }
                    }
                    db.execute("UPDATE OR IGNORE playlist_tracks SET track_id = ? WHERE track_id = ?", [onto, &between(from)])?;
                    db.execute("DELETE FROM playlist_tracks WHERE track_id = ?", [between(from)])?;
                }
                _ => {
                    db.execute(&format!("UPDATE {table} SET {column} = ? WHERE {column} = ?"), [onto, &between(from)])?;
                }
            }
        }
    }
    // A song set aside stays set aside under its new id, the same two steps; set aside under
    // both, it is one row.
    let marks = vec!["?"; froms.len()].join(", ");
    let aside: Vec<String> = {
        let mut query = db.prepare(&format!("SELECT key FROM set_aside WHERE kind = 'track' AND key IN ({marks})"))?;
        let rows = query.query_map(rusqlite::params_from_iter(&froms), |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    if !aside.is_empty() {
        let marks = vec!["?"; aside.len()].join(", ");
        db.execute(
            &format!("UPDATE set_aside SET key = 'moving:' || key WHERE kind = 'track' AND key IN ({marks})"),
            rusqlite::params_from_iter(&aside),
        )?;
        for from in &aside {
            db.execute("UPDATE OR IGNORE set_aside SET key = ? WHERE kind = 'track' AND key = ?", [to[from.as_str()], &between(from)])?;
            db.execute("DELETE FROM set_aside WHERE kind = 'track' AND key = ?", [between(from)])?;
        }
    }

    // An entry dropped from a list that had both leaves a gap, and the lists are kept numbered
    // from nought without one.
    for list in lists {
        let members: Vec<String> = {
            let mut query = db.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ? ORDER BY position")?;
            let rows = query.query_map([list], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (position, member) in members.iter().enumerate() {
            db.execute(
                "UPDATE playlist_tracks SET position = ? WHERE playlist_id = ? AND track_id = ?",
                rusqlite::params![position as i64, list, member],
            )?;
        }
    }

    for from in &froms {
        if !stays(from) {
            db.execute("DELETE FROM track_files WHERE track_id = ?", [from])?;
        }
        db.execute("DELETE FROM track_pairs WHERE state != 'apart' AND (old_id = ? OR new_id = ?)", [from, from])?;
    }
    Ok(())
}

/// Joins songs (mergeSongs): everything filed under each first is filed under its second, all of
/// it or none; the question of whether the two were one, if it was being asked, put away.
pub fn merge_songs(db: &Connection, moves: &[(String, String)], stays: impl Fn(&str) -> bool) -> rusqlite::Result<()> {
    db.execute_batch("SAVEPOINT merging")?;
    let done = (|| {
        for (from, onto) in moves {
            db.execute("DELETE FROM track_pairs WHERE old_id = ? AND new_id = ?", [from, onto])?;
        }
        readdress(db, moves, &stays)
    })();
    match done {
        Ok(()) => db.execute_batch("RELEASE merging"),
        Err(error) => {
            db.execute_batch("ROLLBACK TO merging; RELEASE merging")?;
            Err(error)
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::Value;

    pub(in crate::upkeep) fn data() -> Value {
        serde_json::from_str(include_str!("../../data/upkeep.json")).expect("data/upkeep.json reads")
    }

    /// A database made as the phone makes one, holding the made-up rows the phone's code was
    /// tried on ([history]'s `before`).
    pub(in crate::upkeep) fn filled(history: &Value) -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        for (table, rows) in history["before"].as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let row = row.as_object().unwrap();
                let columns: Vec<&String> = row.keys().collect();
                let marks = vec!["?"; columns.len()].join(", ");
                let values: Vec<rusqlite::types::Value> = row.values().map(value_of).collect();
                db.execute(
                    &format!("INSERT INTO {table} ({}) VALUES ({marks})", columns.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(", ")),
                    rusqlite::params_from_iter(values),
                )
                .unwrap();
            }
        }
        db
    }

    fn value_of(value: &Value) -> rusqlite::types::Value {
        use rusqlite::types::Value as Sql;
        match value {
            Value::Null => Sql::Null,
            Value::String(text) => Sql::Text(text.clone()),
            Value::Number(n) if n.is_i64() => Sql::Integer(n.as_i64().unwrap()),
            Value::Number(n) => Sql::Real(n.as_f64().unwrap()),
            other => Sql::Text(other.to_string()),
        }
    }

    /// The tables as the phone's test read them back, in its order, as JSON.
    pub(in crate::upkeep) fn dump(db: &Connection, history: &Value) -> Value {
        let order = |table: &str| match table {
            "plays" | "skips" | "playlists" | "tape_marks" | "tape_listens" => "id",
            "playlist_tracks" => "playlist_id, position, track_id",
            "track_tags" => "track_id, tag",
            "lyric_translations" => "track_id, target",
            "set_aside" => "kind, key",
            "track_pairs" => "old_id, new_id",
            _ => "track_id",
        };
        let mut out = serde_json::Map::new();
        for (table, columns) in history["columns"].as_object().unwrap() {
            let columns = columns.as_str().unwrap();
            let mut query = db.prepare(&format!("SELECT {columns} FROM {table} ORDER BY {}", order(table))).unwrap();
            let names: Vec<String> = query.column_names().into_iter().map(String::from).collect();
            let rows: Vec<Value> = query
                .query_map([], |row| {
                    let mut said = serde_json::Map::new();
                    for (at, name) in names.iter().enumerate() {
                        let value = match row.get_ref(at)? {
                            ValueRef::Null => Value::Null,
                            ValueRef::Integer(n) => Value::from(n),
                            ValueRef::Real(n) => Value::from(n),
                            ValueRef::Text(t) | ValueRef::Blob(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
                        };
                        said.insert(name.clone(), value);
                    }
                    Ok(Value::Object(said))
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            out.insert(table.clone(), Value::Array(rows));
        }
        Value::Object(out)
    }

    /// Tables compared row by row, numbers as numbers (a whole number and the same real are one).
    pub(in crate::upkeep) fn same_tables(found: &Value, said: &Value, case: &str) {
        for (table, rows) in said.as_object().unwrap() {
            let found = found[table].as_array().unwrap();
            let rows = rows.as_array().unwrap();
            assert_eq!(found.len(), rows.len(), "{case}: {table}: {found:?} against {rows:?}");
            for (a, b) in found.iter().zip(rows) {
                for (column, value) in b.as_object().unwrap() {
                    let mine = &a[column];
                    let same = match (mine.as_f64(), value.as_f64()) {
                        (Some(x), Some(y)) => x == y,
                        _ => mine == value,
                    };
                    assert!(same, "{case}: {table}.{column}: {mine} against {value} in {b}");
                }
            }
        }
    }

    /// A history moved onto another song as the phone moves it: details, tags, words and
    /// translations joined by the backup's rules, listens and lists and covers moved where they
    /// lie, a list holding both numbered again, set aside once, where the file was written down
    /// let go of unless it stays, what was asked about it put away but for what was said apart.
    #[test]
    fn moves_a_history_as_the_phone_does() {
        let data = data();
        let history = &data["history"];
        for case in history["moved"].as_array().unwrap() {
            let db = filled(history);
            let moves: Vec<(String, String)> = case["moves"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| (m["from"].as_str().unwrap().into(), m["to"].as_str().unwrap().into()))
                .collect();
            let stays: Vec<String> = serde_json::from_value(case["stays"].clone()).unwrap();
            merge_songs(&db, &moves, |id| stays.iter().any(|s| s == id)).unwrap();
            same_tables(&dump(&db, history), &case["tables"], &format!("{moves:?}"));
        }
    }
}

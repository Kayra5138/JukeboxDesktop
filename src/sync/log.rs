//! The change log (docs/sync-protocol.md §5, §6): every change a device makes is an entry
//! (device, sequence, clock, kind, key, value), kept in the shared database's `sync_log` beside
//! the highest sequence held of each device (`sync_seen`, the vector a `have` sends). Entries
//! are passed on as they are, third devices' too; what one means is decided by apply.rs.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::hlc::Hlc;

/// The tables the sync keeps in the shared database, which the phone makes with the same text
/// (its own migration, with this text). Made where they are missing, after
/// the phone's migrations, so that the desktop does not take a migration's number the phone
/// may yet give to something else:
///  - `sync_log`: the entries held, by (device, seq); `ms`, `counter` the clock; `value` the
///    JSON, NULL for a tombstone; `applied` 0 while an entry is held but not yet made real
///    (§5.2, "applying may wait").
///  - `sync_seen`: the highest seq held of each device, this one's own too (never lowered, so
///    that compacting the log never gives a sequence number out twice).
///  - `sync_songs`: which local song each sid is, with the fingerprint it was matched by.
///  - `sync_ids`: which local thing each shared id of another kind is: a list (`list`, the
///    playlist's row id) or a tape's mark (`mark`, the tape_marks row id), whose local ids are
///    numbers counted on each device (phase 2).
pub const TABLES: &str = "
CREATE TABLE IF NOT EXISTS sync_log (
  device  TEXT    NOT NULL,
  seq     INTEGER NOT NULL,
  ms      INTEGER NOT NULL,
  counter INTEGER NOT NULL,
  kind    TEXT    NOT NULL,
  key     TEXT    NOT NULL,
  value   TEXT,
  applied INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (device, seq)
);
CREATE INDEX IF NOT EXISTS sync_log_kind_key ON sync_log (kind, key);
CREATE TABLE IF NOT EXISTS sync_seen (
  device TEXT PRIMARY KEY NOT NULL,
  seq    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_songs (
  sid      TEXT PRIMARY KEY NOT NULL,
  track_id TEXT,
  size     INTEGER,
  dur_s    INTEGER,
  tail     TEXT
);
CREATE INDEX IF NOT EXISTS sync_songs_track ON sync_songs (track_id);
CREATE TABLE IF NOT EXISTS sync_ids (
  kind  TEXT NOT NULL,
  gid   TEXT NOT NULL,
  local TEXT NOT NULL,
  PRIMARY KEY (kind, gid)
);
CREATE INDEX IF NOT EXISTS sync_ids_local ON sync_ids (kind, local);
";

/// The kinds every entry of which is kept: nothing supersedes a play.
pub const APPENDED: &[&str] = &["play", "skip", "tape.listen"];

/// One change, as it travels (§5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub d: String,
    pub s: i64,
    pub c: String,
    pub k: String,
    pub key: String,
    #[serde(default)]
    pub v: Value,
}

impl Entry {
    pub fn clock(&self) -> Hlc {
        Hlc::read(&self.c).unwrap_or_default()
    }
}

/// The highest seq held of each device.
pub type Vector = BTreeMap<String, i64>;

/// The vector held.
pub fn vector(db: &Connection) -> rusqlite::Result<Vector> {
    let mut query = db.prepare("SELECT device, seq FROM sync_seen")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

/// The latest clock held, which this device's clock starts from.
pub fn latest_clock(db: &Connection) -> rusqlite::Result<Hlc> {
    let latest: Option<(i64, i64)> = db
        .query_row("SELECT ms, counter FROM sync_log ORDER BY ms DESC, counter DESC LIMIT 1", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(latest.map(|(ms, counter)| Hlc { ms, counter: counter as u32 }).unwrap_or_default())
}

fn stored(value: &Value) -> Option<String> {
    (!value.is_null()).then(|| value.to_string())
}

fn entry_of(row: &rusqlite::Row) -> rusqlite::Result<Entry> {
    let value: Option<String> = row.get(5)?;
    Ok(Entry {
        d: row.get(0)?,
        s: row.get(1)?,
        c: Hlc { ms: row.get(2)?, counter: row.get::<_, i64>(3)? as u32 }.to_string(),
        k: row.get(4)?,
        key: row.get(6)?,
        v: value.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(Value::Null),
    })
}

const COLUMNS: &str = "device, seq, ms, counter, kind, value, key";

fn insert(db: &Connection, entry: &Entry, applied: bool) -> rusqlite::Result<usize> {
    let clock = entry.clock();
    db.execute(
        "INSERT OR IGNORE INTO sync_log (device, seq, ms, counter, kind, key, value, applied) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![entry.d, entry.s, clock.ms, clock.counter, entry.k, entry.key, stored(&entry.v), applied],
    )
}

fn raise_seen(db: &Connection, device: &str, seq: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO sync_seen (device, seq) VALUES (?1, ?2) ON CONFLICT(device) DO UPDATE SET seq = max(seq, excluded.seq)",
        params![device, seq],
    )?;
    Ok(())
}

/// Logs a change made here: the next seq of [me], the clock stepped on from [clock] at [now].
/// Already made real, so applied.
pub fn record(db: &Connection, me: &str, clock: &mut Hlc, now: i64, kind: &str, key: &str, value: Value) -> rusqlite::Result<Entry> {
    let seq = vector(db)?.get(me).copied().unwrap_or(0) + 1;
    *clock = clock.local(now);
    let entry = Entry { d: me.into(), s: seq, c: clock.to_string(), k: kind.into(), key: key.into(), v: value };
    insert(db, &entry, true)?;
    raise_seen(db, me, seq)?;
    Ok(entry)
}

/// What [their] vector lacks of what is held, oldest first, at most [most].
pub fn missing(db: &Connection, their: &Vector, most: usize) -> rusqlite::Result<Vec<Entry>> {
    let mut out = Vec::new();
    let mut query = db.prepare(&format!("SELECT {COLUMNS} FROM sync_log WHERE device = ?1 AND seq > ?2 ORDER BY seq"))?;
    for (device, held) in vector(db)? {
        let had = their.get(&device).copied().unwrap_or(0);
        if held > had {
            out.extend(query.query_map(params![device, had], entry_of)?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
    }
    // Oldest first; within a device its clock grows with its seq, so this keeps each device's
    // entries in order, which the receiver's gap rule needs.
    out.sort_by(|a, b| a.clock().cmp(&b.clock()).then_with(|| a.d.cmp(&b.d)).then_with(|| a.s.cmp(&b.s)));
    out.truncate(most);
    Ok(out)
}

/// A batch with a gap in a device's sequence: nothing of it is taken (§10).
#[derive(Debug, PartialEq)]
pub struct Gap;

/// The entries of [batch] that are new here, in each device's order; Gap if any device's
/// would leave a hole after what is held.
pub fn new_in(db: &Connection, batch: &[Entry]) -> rusqlite::Result<Result<Vec<Entry>, Gap>> {
    let seen = vector(db)?;
    let mut by_device: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
    for entry in batch {
        by_device.entry(&entry.d).or_default().push(entry);
    }
    let mut fresh = Vec::new();
    for (device, mut entries) in by_device {
        entries.sort_by_key(|e| e.s);
        let mut next = seen.get(device).copied().unwrap_or(0) + 1;
        for entry in entries {
            if entry.s < next {
                continue;
            }
            if entry.s != next {
                return Ok(Err(Gap));
            }
            fresh.push(entry.clone());
            next += 1;
        }
    }
    Ok(Ok(fresh))
}

/// Keeps [entry] received, and whether it was made real; its device's seq raised.
pub fn keep(db: &Connection, entry: &Entry, applied: bool) -> rusqlite::Result<()> {
    insert(db, entry, applied)?;
    raise_seen(db, &entry.d, entry.s)
}

/// The latest entry held for ([kind], [key]) other than [except] (device, seq).
pub fn latest(db: &Connection, kind: &str, key: &str, except: Option<(&str, i64)>) -> rusqlite::Result<Option<Entry>> {
    let (device, seq) = except.unwrap_or(("", -1));
    db.query_row(
        &format!(
            "SELECT {COLUMNS} FROM sync_log WHERE kind = ?1 AND key = ?2 AND NOT (device = ?3 AND seq = ?4)
             ORDER BY ms DESC, counter DESC, device DESC LIMIT 1"
        ),
        params![kind, key, device, seq],
        entry_of,
    )
    .optional()
}

/// Whether [entry] is the state of its (kind, key): later than every other entry held for it.
pub fn is_latest(db: &Connection, entry: &Entry) -> rusqlite::Result<bool> {
    Ok(match latest(db, &entry.k, &entry.key, Some((&entry.d, entry.s)))? {
        None => true,
        Some(other) => super::hlc::later((entry.clock(), &entry.d), (other.clock(), &other.d)).is_gt(),
    })
}

/// The entries held but not yet made real, oldest first: tried again when what they wait on
/// (a song's match) arrives.
pub fn waiting(db: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut query = db.prepare(&format!("SELECT {COLUMNS} FROM sync_log WHERE applied = 0 ORDER BY ms, counter, device"))?;
    let rows = query.query_map([], entry_of)?;
    rows.collect()
}

pub fn set_applied(db: &Connection, entry: &Entry) -> rusqlite::Result<()> {
    db.execute("UPDATE sync_log SET applied = 1 WHERE device = ?1 AND seq = ?2", params![entry.d, entry.s])?;
    Ok(())
}

/// Drops what every paired device has acknowledged ([acked], the least of their vectors) and
/// a later entry for the same (kind, key) supersedes. Plays, skips and tape listens are never
/// dropped.
pub fn compact(db: &Connection, acked: &Vector) -> rusqlite::Result<usize> {
    let mut dropped = 0;
    for (device, seq) in acked {
        dropped += db.execute(
            "DELETE FROM sync_log AS old WHERE device = ?1 AND seq <= ?2 AND kind NOT IN ('play', 'skip', 'tape.listen')
             AND EXISTS (SELECT 1 FROM sync_log AS new WHERE new.kind = old.kind AND new.key = old.key
               AND (new.ms > old.ms OR (new.ms = old.ms AND (new.counter > old.counter
                 OR (new.counter = old.counter AND new.device > old.device)))))",
            params![device, seq],
        )?;
    }
    Ok(dropped)
}

#[cfg(test)]
pub(crate) fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    db
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(d: &str, s: i64, c: &str, k: &str, key: &str, v: Value) -> Entry {
        Entry { d: d.into(), s, c: c.into(), k: k.into(), key: key.into(), v }
    }

    /// Changes made here are numbered from 1 without gaps and timed by the clock; what another
    /// vector lacks is found oldest first; a batch with a hole is refused, one repeated is
    /// nothing new.
    #[test]
    fn records_finds_and_takes() {
        let db = database();
        let mut clock = Hlc::default();
        let a = record(&db, "me", &mut clock, 100, "setting", "ui:theme", "glass".into()).unwrap();
        let b = record(&db, "me", &mut clock, 90, "setting", "ui:theme", Value::Null).unwrap();
        assert_eq!((a.s, a.c.as_str(), b.s, b.c.as_str()), (1, "100.0", 2, "100.1"));
        assert_eq!(vector(&db).unwrap(), Vector::from([("me".into(), 2)]));
        assert_eq!(missing(&db, &Vector::new(), 10).unwrap(), [a.clone(), b.clone()]);
        assert_eq!(missing(&db, &Vector::from([("me".into(), 1)]), 10).unwrap(), [b.clone()]);
        assert_eq!(missing(&db, &Vector::new(), 1).unwrap(), [a.clone()]);
        assert_eq!(latest_clock(&db).unwrap().to_string(), "100.1");

        let theirs = [entry("you", 1, "50.0", "play", "s", Value::Null), entry("you", 3, "52.0", "play", "s", Value::Null)];
        assert_eq!(new_in(&db, &theirs).unwrap(), Err(Gap));
        let fresh = new_in(&db, &theirs[..1]).unwrap().unwrap();
        keep(&db, &fresh[0], true).unwrap();
        assert!(new_in(&db, &theirs[..1]).unwrap().unwrap().is_empty());
        assert_eq!(vector(&db).unwrap()["you"], 1);
    }

    /// Every case of the vectors' latest-wins, in the given order and backwards, leaves the
    /// state they say: the latest entry of each (kind, key), and every play once.
    #[test]
    fn the_latest_wins_as_the_vectors_say() {
        for case in crate::sync::vectors()["latest_wins"].as_array().unwrap() {
            let ops: Vec<Entry> = serde_json::from_value(case["ops"].clone()).unwrap();
            for order in [ops.clone(), ops.iter().rev().cloned().collect()] {
                let db = database();
                // Kept as they come, not through the gap rule: the cases number each
                // device's entries from wherever they like.
                for op in &order {
                    keep(&db, op, true).unwrap();
                }
                let mut state = serde_json::Map::new();
                let plays: i64 = db.query_row("SELECT count(*) FROM sync_log WHERE kind = 'play'", [], |r| r.get(0)).unwrap();
                state.insert("plays".into(), plays.into());
                for op in ops.iter().filter(|op| op.k != "play") {
                    let won = latest(&db, &op.k, &op.key, None).unwrap().unwrap();
                    state.insert(format!("{}|{}", op.k, op.key), won.v);
                }
                assert_eq!(Value::Object(state), case["state"], "{}", case["name"]);
            }
        }
    }

    /// Compacting drops only what all have and something later supersedes; plays stay.
    #[test]
    fn compacts_what_is_superseded_and_acknowledged() {
        let db = database();
        let mut clock = Hlc::default();
        record(&db, "me", &mut clock, 1, "song.fav", "s", true.into()).unwrap();
        record(&db, "me", &mut clock, 2, "play", "s", Value::Null).unwrap();
        record(&db, "me", &mut clock, 3, "play", "s", Value::Null).unwrap();
        record(&db, "me", &mut clock, 4, "song.fav", "s", Value::Null).unwrap();
        record(&db, "me", &mut clock, 5, "song.fav", "t", true.into()).unwrap();
        assert_eq!(compact(&db, &Vector::new()).unwrap(), 0);
        assert_eq!(compact(&db, &Vector::from([("me".into(), 5)])).unwrap(), 1);
        let left: i64 = db.query_row("SELECT count(*) FROM sync_log", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 4);
        // The vector is kept, so the next change is still numbered on.
        assert_eq!(record(&db, "me", &mut clock, 6, "x", "y", Value::Null).unwrap().s, 6);
    }
}

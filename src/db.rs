//! The database the desktop shares with the phone: the same tables, made the same way, so that
//! what one keeps the other can read (a backup made by either now, keeping in step later). The
//! tables and their migrations are the phone's own (src/lib/db/migrations.ts in the Android
//! repo), exported to data/schema.json by scripts/export-phone.mjs; this is its migrate(), step
//! for step, and the test at the foot holds what it makes to what the phone's makes.

use std::path::Path;

use rusqlite::Connection;
use serde::Deserialize;

const SCHEMA: &str = include_str!("../data/schema.json");

#[derive(Deserialize)]
struct Schema {
    base: String,
    migrations: Vec<String>,
}

fn schema() -> Schema {
    serde_json::from_str(SCHEMA).expect("data/schema.json reads")
}

/// Opens the database at [path], made or brought up to date, as the phone opens its own
/// (src/lib/db/index.ts): written ahead to a log, synced as often as that needs.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let anew = std::fs::metadata(path).map_or(true, |m| m.len() == 0);
    let mut database = Connection::open(path)?;
    // Another connection writing (the sync's batch, a lookup) is waited for, not taken for a
    // database that cannot be opened: every opening writes (`migrate`), and one refused at once
    // left a making of covers with no music folder, which cleared every cover away and made them
    // again wrongly, at each of the sync's rounds (songs in paper sleeves).
    database.busy_handler(Some(wait_busy))?;
    database.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    // Brought up to date once for each database file while the app runs, not at every opening:
    // the window opens it for a heart, a listen, the queue, and each opening's checks and its
    // cleaning of listens kept twice cost a few milliseconds of the window's frames
    // (the first seconds stuttered, the player's showing 77 ms). A file made anew (another
    // created in its place) is brought up to date again, and so is one that was not there or was
    // empty: Windows gives a file made within seconds of another's removal, under the same name,
    // the time the other was made.
    let file = (path.to_path_buf(), std::fs::metadata(path).and_then(|m| m.created()).ok());
    let mut migrated = MIGRATED.lock().unwrap_or_else(|p| p.into_inner());
    if anew || !migrated.contains(&file) {
        migrate(&database)?;
        migrated.insert(file);
    }
    Ok(database)
}

/// The database files brought up to date in this run, by their place and when each was made.
static MIGRATED: std::sync::Mutex<std::collections::BTreeSet<(std::path::PathBuf, Option<std::time::SystemTime>)>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// How long an opening, or a change, waits for another connection's change to be over.
pub const BUSY: std::time::Duration = std::time::Duration::from_secs(10);

thread_local! {
    /// How long this thread has waited for other connections' changes, for the window's watch of
    /// its first seconds to tell a pause spent waiting on the database (`waited`).
    static WAITED: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

/// SQLite's wait for a connection kept out by another's change, [tries] times so far: a short
/// sleep and another try, up to [BUSY] in all; the time slept counted for this thread.
fn wait_busy(tries: i32) -> bool {
    let step = std::time::Duration::from_millis(match tries {
        0 => 1,
        1 => 2,
        2 => 5,
        _ => 10,
    });
    // The steps after the first few are ten milliseconds each: so many of them are [BUSY].
    if std::time::Duration::from_millis(10) * tries.max(0) as u32 > BUSY {
        return false;
    }
    std::thread::sleep(step);
    WAITED.with(|all| all.set(all.get() + step));
    true
}

/// How long this thread has waited for the database since last asked, and nothing from now.
pub fn waited() -> std::time::Duration {
    WAITED.with(|all| all.replace(std::time::Duration::ZERO))
}

/// A change made whole or not at all, which may be made inside another (`work`): a transaction
/// of its own where none is open, else a savepoint within the one that is. The sync makes a
/// batch it receives real in one transaction, through the same building blocks the app changes
/// things with (src/sync/apply.rs), and each of those keeps its own change whole: two BEGINs
/// would refuse the second.
pub struct Work<'a> {
    database: &'a Connection,
    savepoint: Option<String>,
    open: bool,
}

static SAVEPOINTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Begins a change on [database], within one already begun if there is one.
pub fn work(database: &Connection) -> rusqlite::Result<Work<'_>> {
    let savepoint = if database.is_autocommit() {
        database.execute_batch("BEGIN")?;
        None
    } else {
        let name = format!("work_{}", SAVEPOINTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        database.execute_batch(&format!("SAVEPOINT {name}"))?;
        Some(name)
    };
    Ok(Work { database, savepoint, open: true })
}

impl Work<'_> {
    pub fn commit(mut self) -> rusqlite::Result<()> {
        self.open = false;
        match &self.savepoint {
            Some(name) => self.database.execute_batch(&format!("RELEASE {name}")),
            None => self.database.execute_batch("COMMIT"),
        }
    }
}

impl Drop for Work<'_> {
    /// Not committed: undone.
    fn drop(&mut self) {
        if self.open {
            let _ = match &self.savepoint {
                Some(name) => self.database.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}")),
                None => self.database.execute_batch("ROLLBACK"),
            };
        }
    }
}

impl std::ops::Deref for Work<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.database
    }
}

/// Brings [database] up to date (migrate() on the phone): the base schema wherever the database
/// has not had it as it is written now, told by its mark in the application id, then each
/// migration it has not had, each in a transaction with the version it brings it to.
pub fn migrate(database: &Connection) -> rusqlite::Result<i64> {
    let Schema { base, migrations } = schema();
    let target = migrations.len() as i64;
    let baseline = baseline_of(database)?;
    let mark = schema_mark(&base);
    let had: i64 = database.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    if baseline < target || had != i64::from(mark) {
        atomically(database, &format!("{base} PRAGMA application_id = {mark};"))?;
    }
    for version in baseline..target {
        let migration = &migrations[version as usize];
        atomically(database, &format!("{migration} PRAGMA user_version = {};", version + 1))?;
    }
    // The sync's tables (src/sync/log.rs), made where missing rather than as a numbered
    // migration until the phone's own migration makes them with the same text: a number taken
    // here could be one the phone gives to something else first.
    atomically(database, crate::sync::log::TABLES)?;
    atomically(database, TWIN_PLAYS)?;
    Ok(target)
}

/// A listen kept twice, begun at the same moment under the same name and heard as long, under one
/// id or where either is a name for a song not here (`absent:`, written two ways): the later ones gone, and
/// anything that names them (the phone's history had come in a second time beside a
/// backup's, sync::apply::heard_already). Done at each opening rather than as a numbered
/// migration, whose numbers are the phone's to give; with no twins it changes nothing.
pub const TWIN_PLAYS: &str = "
    CREATE TEMP TABLE IF NOT EXISTS twin_plays (id INTEGER PRIMARY KEY);
    DELETE FROM twin_plays;
    INSERT INTO twin_plays SELECT b.id FROM plays b WHERE EXISTS (
        SELECT 1 FROM plays a WHERE a.id < b.id AND a.started_at = b.started_at
          AND lower(a.title) IS lower(b.title) AND a.seconds_played = b.seconds_played
          AND (a.track_id = b.track_id OR a.track_id LIKE 'absent:%' OR b.track_id LIKE 'absent:%'));
    DELETE FROM listenbrainz_listens WHERE play_id IN (SELECT id FROM twin_plays);
    DELETE FROM plays WHERE id IN (SELECT id FROM twin_plays);
    DROP TABLE twin_plays;
";

/// Where the database stands: its version, or 1 for one from before versions that already has
/// the tags table, which had the first migration's work done every time it opened (baselineOf).
fn baseline_of(database: &Connection) -> rusqlite::Result<i64> {
    let version: i64 = database.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > 0 {
        return Ok(version);
    }
    let tags: i64 = database.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'track_tags'",
        [],
        |row| row.get(0),
    )?;
    Ok(if tags > 0 { 1 } else { 0 })
}

/// [sql] whole or not at all: a statement failing half way leaves nothing done (applyAtomically).
fn atomically(database: &Connection, sql: &str) -> rusqlite::Result<()> {
    // Writing from the start: a change begun as a reading and turned into a writing after another
    // connection wrote is refused without waiting (SQLITE_BUSY_SNAPSHOT), where one that asks to
    // write first waits its turn (BUSY).
    database.execute_batch(&format!("BEGIN IMMEDIATE; {sql} COMMIT;")).inspect_err(|_| {
        let _ = database.execute_batch("ROLLBACK");
    })
}

/// The phone's mark of a text (schemaMark): FNV-1a over its UTF-16 code units, as JavaScript
/// reads a string, signed as SQLite keeps it and never nought.
pub fn schema_mark(text: &str) -> i32 {
    match fnv1a(text) as i32 {
        0 => 1,
        mark => mark,
    }
}

/// FNV-1a over the UTF-16 code units of [text], as the phone hashes a string in JavaScript
/// (schemaMark here, a missing song's id in a backup).
pub fn fnv1a(text: &str) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for unit in text.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database is brought up to date at its first opening in a run, not at each: a listen
    /// kept twice after it is left for the next run (the cleaning is done at each opening of the
    /// app), and a file made anew in its place is brought up to date again.
    #[test]
    fn a_database_is_brought_up_to_date_once_a_run() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("jukebox.db");
        let first = open(&path).unwrap();
        first.execute_batch("PRAGMA user_version = 0; DROP TABLE track_tags;").unwrap();
        drop(first);
        let again = open(&path).unwrap();
        let version: i64 = again.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version, 0, "not brought up to date a second time");
        drop(again);
        std::fs::remove_file(&path).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let anew = open(&path).unwrap();
        let version: i64 = anew.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert!(version > 0, "a file made anew is brought up to date");
    }

    /// Opened while another connection is writing, the database waits for it rather than being
    /// refused (a refused opening made the covers with no music folder).
    #[test]
    fn an_opening_waits_for_a_change_under_way() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("jukebox.db");
        let writer = open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE; INSERT INTO plays (id, track_id, title, started_at, seconds_played, completed) VALUES (1, 'a', 'A', 1, 1, 1);").unwrap();
        let done = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            writer.execute_batch("COMMIT").unwrap();
        });
        let opened = open(&path);
        done.join().unwrap();
        assert!(opened.is_ok(), "{:?}", opened.err());
    }

    fn objects(database: &Connection) -> Vec<(String, String, String, String)> {
        let mut query = database
            .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY type, name")
            .unwrap();
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// A listen kept twice goes at the next opening, the first kept and what names the second with
    /// it; two listens of one song at one moment heard for different times both stay.
    #[test]
    fn a_listen_kept_twice_goes_at_the_next_opening() {
        let database = Connection::open_in_memory().unwrap();
        migrate(&database).unwrap();
        database
            .execute_batch(
                "INSERT INTO plays (id, track_id, title, started_at, seconds_played, completed) VALUES
                   (1, 'desktop:10', 'The Forbidden Fruits', 5000, 14.038, 1),
                   (2, 'desktop:11', 'Other', 9000, 30, 1),
                   (3, 'desktop:10', 'The Forbidden Fruits', 5000, 14.038, 1),
                   (4, 'desktop:11', 'Other', 9000, 12, 0),
                   (5, 'absent:x', 'the forbidden fruits', 5000, 14.038, 1);
                 INSERT INTO listenbrainz_listens (play_id, state, at) VALUES (3, 'sent', 1);",
            )
            .unwrap();
        migrate(&database).unwrap();
        let ids: Vec<i64> =
            database.prepare("SELECT id FROM plays ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(ids, [1, 2, 4]);
        let named: i64 = database.query_row("SELECT count(*) FROM listenbrainz_listens", [], |r| r.get(0)).unwrap();
        assert_eq!(named, 0);
    }

    /// The database made here is the phone's, table for table and index for index, at its
    /// version and with its mark.
    #[test]
    fn makes_the_phones_database() {
        let exported: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
        let database = Connection::open_in_memory().unwrap();
        let version = migrate(&database).unwrap();
        assert_eq!(version, exported["version"].as_i64().unwrap());
        let user_version: i64 = database.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(user_version, version);
        let mark: i64 = database.query_row("PRAGMA application_id", [], |r| r.get(0)).unwrap();
        assert_eq!(mark, exported["mark"].as_i64().unwrap());
        let phone: Vec<(String, String, String, String)> = exported["tables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                let field = |k: &str| t[k].as_str().unwrap().to_string();
                (field("type"), field("name"), field("tbl_name"), field("sql"))
            })
            .collect();
        // The sync's tables are the desktop's until the phone's migration makes them; once it
        // does, they are held to its text (whitespace aside: SQLite keeps the statement as typed).
        let sync = |name: &str| name.starts_with("sync_");
        let ours: Vec<_> = objects(&database).into_iter().filter(|(_, name, ..)| !sync(name) || phone.iter().any(|p| sync(&p.1))).collect();
        let squeezed = |sql: &str| sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let pair = |all: Vec<(String, String, String, String)>| all.into_iter().map(|(t, n, b, sql)| (t, n, b, squeezed(&sql))).collect::<Vec<_>>();
        assert_eq!(pair(ours), pair(phone));
    }

    /// Opened again, a database up to date is left as it is.
    #[test]
    fn leaves_a_database_up_to_date_alone() {
        let database = Connection::open_in_memory().unwrap();
        migrate(&database).unwrap();
        database.execute("INSERT INTO settings (key, value) VALUES ('kept', 'yes')", []).unwrap();
        migrate(&database).unwrap();
        let kept: String = database.query_row("SELECT value FROM settings WHERE key = 'kept'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "yes");
    }

    /// The marks the phone's schemaMark gives (worked out in Node): the empty text, a letter
    /// outside the first plane (two UTF-16 units, as JavaScript counts it) and Turkish.
    #[test]
    fn marks_as_the_phone_does() {
        assert_eq!(schema_mark(""), -2128831035);
        assert_eq!(schema_mark("𝄞"), -622851641);
        assert_eq!(schema_mark("şarkı"), -1721141847);
    }
}

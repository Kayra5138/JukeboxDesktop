//! Where Discover's list is written down, and the songs that are kept away (the phone's
//! discover/store.ts), in the shared database's `discover_state` and `discover_exclusions` and
//! its settings under `discover:settings`, as the phone writes them: a list the phone wrote opens
//! here and the other way round.
//!
//! The list and the pool it was drawn from are kept apart. They used to be one piece of JSON,
//! written whole whenever anything about either changed, and something changed about once a
//! second while a song was downloading: the pool is every song the catalogue came back with,
//! several hundred of them, and all of it was put into words and written each time. The pool
//! changes when the catalogue is asked, which is every few days. So it has a row of its own,
//! written then; the list has another, a few kilobytes, written when the list is a different list.
//! Whoever writes says which of the two changed (`core::unwritten`).
//!
//! Both rows are in `discover_state`, which has always been a name and a piece of text.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use super::before::migrated;
use super::core::{AwayReason, Item, Kept, Problem, Song, Staged, empty, song_key};
use super::policy::{DAY, DiscoverSettings, settings_from};

/// The setting Discover's choices are kept under, the phone's own key.
pub const SETTINGS_KEY: &str = "discover:settings";

pub fn read_discover_settings() -> DiscoverSettings {
    let stored = crate::settings::read(SETTINGS_KEY).unwrap_or_else(|| "{}".into());
    settings_from(&serde_json::from_str(&stored).unwrap_or(Value::Null))
}

pub fn save_discover_settings(value: &DiscoverSettings) {
    let made = settings_from(&serde_json::to_value(value).unwrap_or(Value::Null));
    crate::settings::write(SETTINGS_KEY, &serde_json::to_string(&made).expect("settings are written as JSON"));
}

const LIST: &str = "list";
const POOL: &str = "pool";
/// The one row everything was in before. Read once, written out as the two, and removed.
const BEFORE: &str = "current";

/// The list's row as the phone writes it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListRow<'a> {
    version: u32,
    list: &'a [Item],
    staged: &'a Option<Staged>,
    refreshed_at: i64,
    retired: &'a [String],
    attempt_at: i64,
    problem: &'a Option<Problem>,
    fruitless_at: i64,
}

fn row(shared: &Connection, id: &str) -> Option<Value> {
    let found: Option<String> =
        shared.query_row("SELECT data FROM discover_state WHERE id = ?1", [id], |row| row.get(0)).optional().ok().flatten();
    // Unreadable is the same as not there: the list is made again.
    serde_json::from_str(&found?).ok()
}

fn write(shared: &Connection, id: &str, value: &str) -> rusqlite::Result<()> {
    shared.execute(
        "INSERT INTO discover_state (id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![id, value],
    )?;
    Ok(())
}

/// Each of [value]'s elements that reads as a [T], the rest let go.
fn each<T: serde::de::DeserializeOwned>(value: Option<&Value>) -> Vec<T> {
    value
        .and_then(Value::as_array)
        .map(|all| all.iter().filter_map(|one| serde_json::from_value(one.clone()).ok()).collect())
        .unwrap_or_default()
}

fn read<T: serde::de::DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    value.filter(|value| !value.is_null()).and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// What was written down, or nothing at all where Discover has never run.
pub fn read_kept(shared: &Connection, now: i64) -> Kept {
    if let Some(list) = row(shared, LIST).filter(|list| list.get("list").is_some_and(Value::is_array)) {
        let pool = row(shared, POOL);
        return Kept {
            list: each(list.get("list")),
            staged: read(list.get("staged")),
            refreshed_at: list.get("refreshedAt").and_then(Value::as_i64).unwrap_or(0),
            retired: each(list.get("retired")),
            attempt_at: list.get("attemptAt").and_then(Value::as_i64).unwrap_or(0),
            problem: read(list.get("problem")),
            fruitless_at: list.get("fruitlessAt").and_then(Value::as_i64).unwrap_or(0),
            pool: each(pool.as_ref()),
        };
    }
    let Some(before) = row(shared, BEFORE) else { return empty() };
    let kept = migrated(&before, now);
    let moved = (|| -> rusqlite::Result<()> {
        let transaction = shared.unchecked_transaction()?;
        save_list(&transaction, &kept)?;
        save_pool(&transaction, &kept.pool)?;
        transaction.execute("DELETE FROM discover_state WHERE id = ?1", [BEFORE])?;
        transaction.commit()
    })();
    if let Err(error) = moved {
        eprintln!("Discover's list from before could not be written anew: {error}");
    }
    kept
}

/// Writes the list down: everything that is kept but the pool.
pub fn save_list(shared: &Connection, kept: &Kept) -> rusqlite::Result<()> {
    let row = ListRow {
        version: 2,
        list: &kept.list,
        staged: &kept.staged,
        refreshed_at: kept.refreshed_at,
        retired: &kept.retired,
        attempt_at: kept.attempt_at,
        problem: &kept.problem,
        fruitless_at: kept.fruitless_at,
    };
    write(shared, LIST, &serde_json::to_string(&row).expect("a list is written as JSON"))
}

pub fn save_pool(shared: &Connection, pool: &[Song]) -> rusqlite::Result<()> {
    write(shared, POOL, &serde_json::to_string(pool).expect("a pool is written as JSON"))
}

/// How long a song stays out, in days, by why it was put away; None for good.
///
/// For good if it was kept or sent away by name. A song that was on a list and went with it stays
/// out a season if it was heard — it had its hearing and was not kept — and a fortnight if it
/// never was: nobody turned it down, it only happened to be on a list that was refreshed. A month
/// if no recording of it could be found, which is as long as it is worth before looking again.
/// (`expired`, what a song that went with its list was filed under before the two were told
/// apart, is still what such rows say; it was ninety days.)
fn away_days(reason: AwayReason) -> Option<i64> {
    match reason {
        AwayReason::Blocked | AwayReason::Saved => None,
        AwayReason::Played => Some(90),
        AwayReason::Unplayed => Some(14),
        AwayReason::Unmatched => Some(30),
    }
}

pub fn exclude(shared: &Connection, song: &Song, reason: AwayReason, now: i64) -> rusqlite::Result<()> {
    let until = away_days(reason).map(|days| now + days * DAY);
    shared.execute(
        // Dated, so that what was said about an artist's songs can grow old (`taste`). Said again, it is said today.
        "INSERT INTO discover_exclusions (id,song_key,title,artist,reason,until_at,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(id) DO UPDATE SET reason=excluded.reason,until_at=excluded.until_at,created_at=excluded.created_at",
        params![song.recording_mbid, song_key(song), song.title, song.artist, reason.name(), until, now],
    )?;
    Ok(())
}

/// Everything that is being kept away now, by id and by name. An artist's row is in it too, under the names `taste` gives it.
pub fn exclusions(shared: &Connection, now: i64) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(mut statement) = shared.prepare("SELECT id,song_key FROM discover_exclusions WHERE until_at IS NULL OR until_at > ?1")
    else {
        return out;
    };
    let rows = statement.query_map([now], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)));
    for (id, key) in rows.into_iter().flatten().flatten() {
        out.insert(id);
        out.insert(key);
    }
    out
}

/// A song sent away by name, as the list of them shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Blocked {
    pub id: String,
    pub title: String,
    pub artist: String,
}

pub fn blocked_songs(shared: &Connection) -> Vec<Blocked> {
    let Ok(mut statement) = shared.prepare("SELECT id,title,artist FROM discover_exclusions WHERE reason = 'blocked'") else {
        return Vec::new();
    };
    statement
        .query_map([], |row| Ok(Blocked { id: row.get(0)?, title: row.get(1)?, artist: row.get(2)? }))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

pub fn unblock(shared: &Connection, id: &str) -> rusqlite::Result<()> {
    shared.execute("DELETE FROM discover_exclusions WHERE id = ?1 AND reason = 'blocked'", [id])?;
    Ok(())
}

/// The list's row as written, for a test to hold to the phone's.
#[cfg(any(test, feature = "testing"))]
#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub fn list_row(kept: &Kept) -> Value {
    let row = ListRow {
        version: 2,
        list: &kept.list,
        staged: &kept.staged,
        refreshed_at: kept.refreshed_at,
        retired: &kept.retired,
        attempt_at: kept.attempt_at,
        problem: &kept.problem,
        fruitless_at: kept.fruitless_at,
    };
    serde_json::to_value(row).unwrap()
}

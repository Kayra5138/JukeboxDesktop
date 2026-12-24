//! Fetching by itself (docs/sync-protocol.md §8.2b): while a phone's link is open,
//! its songs and tapes that came into its library after the two first met are fetched without
//! being asked for, one at a time as any fetch; what both had before they met stays on the page
//! of songs only on the phone, to be ticked by hand. A song is new by its `song.about`'s `added`
//! (when the file came into the other device's library), never by the about's clock: devices
//! name their songs lazily, so the clock says nothing of when a song came. An about without
//! `added` (every one logged before the rule) is never fetched by itself.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::transfer::Offered;
use super::{log, songs};

/// The local key of the switch, on unless it is "false".
pub const AUTO_FETCH: &str = "sync:autoFetch";
/// A file that failed this many times is left to the page.
pub const MOST_FAILURES: u32 = 2;

/// The local key the first meeting with [peer] is kept under, in ms.
pub fn met_key(peer: &str) -> String {
    format!("sync:met:{peer}")
}

fn setting(db: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()
}

/// Whether new songs are fetched by themselves here.
pub fn is_on(db: &Connection) -> bool {
    setting(db, AUTO_FETCH).ok().flatten().is_none_or(|said| said != "false")
}

/// When this device first met [peer], none before it is written.
pub fn met(db: &Connection, peer: &str) -> rusqlite::Result<Option<i64>> {
    Ok(setting(db, &met_key(peer))?.and_then(|said| said.trim().parse().ok()))
}

/// The first meeting with [peer] kept, at [now], where it is not yet: at the first meeting's
/// seed, or for a device paired before the rule, at its next meeting (§8.2b). True if written.
pub fn meet(db: &Connection, peer: &str, now: i64) -> rusqlite::Result<bool> {
    if met(db, peer)?.is_some() {
        return Ok(false);
    }
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![met_key(peer), now.to_string()],
    )?;
    Ok(true)
}

/// Whether song [sid] of the other device came into its library after [met]: its latest
/// `song.about` says so by its `added`.
pub fn came_after(db: &Connection, sid: &str, met: i64) -> rusqlite::Result<bool> {
    let about = log::latest(db, "song.about", &songs::followed(db, sid)?, None)?;
    Ok(about.and_then(|entry| entry.v["added"].as_i64()).is_some_and(|added| added > met))
}

/// The songs of [peer] to fetch by themselves, read from what its abouts say rather than from
/// its list (the phone names every new song itself, at each sync and on the open link, so
/// asking for the whole list after each round is not needed): every song whose latest
/// about came from it with an `added` after the meeting, not bound here, not failed
/// [MOST_FAILURES] times. Not yet matched against the files here (`transfer::lacking` does).
pub fn from_log(db: &Connection, peer: &str, failures: &HashMap<String, u32>) -> rusqlite::Result<Vec<Offered>> {
    if !is_on(db) {
        return Ok(Vec::new());
    }
    let Some(met) = met(db, peer)? else { return Ok(Vec::new()) };
    let mut query = db.prepare(
        "SELECT DISTINCT l.key FROM sync_log l LEFT JOIN sync_songs s ON s.sid = l.key
         WHERE l.kind = 'song.about' AND l.device = ?1 AND json_extract(l.value, '$.added') > ?2 AND s.track_id IS NULL",
    )?;
    let keys: Vec<String> = query.query_map(params![peer, met], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    drop(query);
    let mut found = Vec::new();
    for sid in keys {
        if failures.get(&sid).copied().unwrap_or(0) >= MOST_FAILURES || !came_after(db, &sid, met)? {
            continue;
        }
        if let Some(offered) = Offered::held(db, &sid)?
            && !found.iter().any(|kept: &Offered| kept.sid == offered.sid)
        {
            found.push(offered);
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// The songs of [peer] that are waited for and cannot be fetched from what was said of them
/// (the rest of a record found on the phone): a correction of theirs waits here
/// (`song.field` not yet made real) while the latest word of them names no file (an about with no
/// `path`: told before the phone had the file, and not told again once it had). Their files are
/// looked for in the phone's list instead (session.rs `want_auto`).
pub fn starving(db: &Connection, peer: &str) -> rusqlite::Result<Vec<String>> {
    let mut query = db.prepare(
        "SELECT DISTINCT substr(key, 1, instr(key, '/') - 1) FROM sync_log
         WHERE kind = 'song.field' AND applied = 0 AND device = ?1 AND instr(key, '/') > 0",
    )?;
    let sids: Vec<String> = query.query_map([peer], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    drop(query);
    let mut found = Vec::new();
    for sid in sids {
        let bound: Option<Option<String>> =
            db.query_row("SELECT track_id FROM sync_songs WHERE sid = ?1", [&sid], |r| r.get(0)).optional()?;
        if bound.flatten().is_some() || Offered::held(db, &sid)?.is_some() {
            continue;
        }
        found.push(sid);
    }
    Ok(found)
}

/// Whether [entries] bring a song of [peer]'s that is new since the meeting and not here: then
/// it is fetched (`from_log`), with no list asked for.
pub fn brings_new(db: &Connection, peer: &str, entries: &[log::Entry]) -> rusqlite::Result<bool> {
    if !is_on(db) {
        return Ok(false);
    }
    let Some(met) = met(db, peer)? else { return Ok(false) };
    for entry in entries.iter().filter(|entry| entry.k == "song.about" && entry.d == peer) {
        let added = entry.v["added"].as_i64().unwrap_or(0);
        let here: Option<Option<String>> =
            db.query_row("SELECT track_id FROM sync_songs WHERE sid = ?1", [&entry.key], |r| r.get(0)).optional()?;
        if added > met && here.flatten().is_none() {
            return Ok(true);
        }
    }
    Ok(false)
}

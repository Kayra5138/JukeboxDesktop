//! The choices kept in the shared database's settings table under the phone's own keys
//! (SETTINGS in its src/lib/db/index.ts), so that a database the phone made opens here as the
//! phone left it, and the other way round. The Settings tab is the window's (crates/app,
//! settings.rs).

use rusqlite::{Connection, OptionalExtension};

use crate::{db, places};

/// The phone's keys for what is kept here (SETTINGS in src/lib/db/index.ts).
pub const THEME: &str = "ui:theme";
pub const ROUNDNESS: &str = "ui:roundness";
pub const COVER_ROUNDNESS: &str = "ui:coverRoundness";
pub const LIBRARY_ROOT: &str = "library:root";
pub const JUMP_SECONDS: &str = "player:jumpSeconds";
/// The period Stats shows, and which reading of it (statsPeriod, statsWhich).
pub const STATS_PERIOD: &str = "stats:period";
pub const STATS_WHICH: &str = "stats:which";

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static KEPT_IN: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// A test's settings kept in a database of its own, on its own thread, never the real one.
#[cfg(any(test, feature = "testing"))]
pub fn keep_in(database: &std::path::Path) {
    KEPT_IN.with(|kept| *kept.borrow_mut() = Some(database.to_path_buf()));
}

/// Where the settings are kept: the shared database.
pub fn database() -> std::path::PathBuf {
    #[cfg(any(test, feature = "testing"))]
    if let Some(database) = KEPT_IN.with(|kept| kept.borrow().clone()) {
        return database;
    }
    places::database()
}

/// A setting as the shared database keeps it, None where it was never set or cannot be read.
pub fn read(key: &str) -> Option<String> {
    read_in(&db::open(&database()).ok()?, key)
}

fn read_in(shared: &Connection, key: &str) -> Option<String> {
    shared
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| row.get(0))
        .optional()
        .ok()
        .flatten()
}

/// Keeps a setting in the shared database, as the phone's writeSetting does; a failure is said
/// and otherwise let go, as there: the choice still holds until the app closes.
pub fn write(key: &str, value: &str) {
    if let Err(error) = db::open(&database()).and_then(|shared| write_in(&shared, key, value)) {
        eprintln!("could not keep the setting {key}: {error}");
    }
}

fn write_in(shared: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    shared.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    // A shared setting goes to the paired devices too (src/sync).
    crate::sync::setting_changed(shared, key, value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A choice kept is read back, a second one over the first, in the phone's table.
    #[test]
    fn keeps_a_choice_in_the_phones_table() {
        let shared = Connection::open_in_memory().unwrap();
        db::migrate(&shared).unwrap();
        assert_eq!(read_in(&shared, THEME), None);
        write_in(&shared, THEME, "sunset").unwrap();
        write_in(&shared, THEME, "glass").unwrap();
        assert_eq!(read_in(&shared, THEME).as_deref(), Some("glass"));
    }
}

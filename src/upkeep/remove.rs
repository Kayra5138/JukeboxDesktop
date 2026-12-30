//! Deleting songs (the phone's media/remove.ts and the song menu's erase): the files go to the
//! system's own trash, where they can be put back from, never deleted outright; once they have
//! gone, what was learned about them goes too, as the phone lets it go: their details, tags,
//! words, a record's cover given to them, a tape's marks, their places in lists, and where their
//! files were written down. Their listens are left alone: kept on purpose so that they outlive
//! the file, what was listened to last year having happened whether or not the file is still
//! here. Nothing of that is let go of for a file that did not go.

use std::path::PathBuf;

use rusqlite::Connection;

/// Lets go of what was learned about songs that no longer exist (forgetTracks), as one change:
/// interrupted half way, the rows left behind would belong to a song nobody visits again.
pub fn forget_tracks(db: &Connection, track_ids: &[String]) -> rusqlite::Result<()> {
    if track_ids.is_empty() {
        return Ok(());
    }
    let ids = serde_json::to_string(track_ids).unwrap_or_default();
    db.execute_batch("SAVEPOINT forgetting")?;
    let done = (|| {
        // A tape's marks too: places in a recording that is no longer there to go back to.
        for table in ["track_metadata", "track_tags", "track_lyrics", "lyric_translations", "shared_covers", "tape_marks", "song_trims"] {
            db.execute(&format!("DELETE FROM {table} WHERE track_id IN (SELECT value FROM json_each(?))"), [&ids])?;
        }
        crate::lists::write::drop_from_every_list(db, track_ids)?;
        // And it stops being looked for (forgetErased, forgetFiles): known to have been erased,
        // not moved.
        db.execute("DELETE FROM track_files WHERE track_id IN (SELECT value FROM json_each(?))", [&ids])?;
        db.execute(
            "DELETE FROM track_pairs WHERE old_id IN (SELECT value FROM json_each(?1)) OR new_id IN (SELECT value FROM json_each(?1))",
            [&ids],
        )?;
        Ok(())
    })();
    match done {
        Ok(()) => db.execute_batch("RELEASE forgetting"),
        Err(error) => {
            db.execute_batch("ROLLBACK TO forgetting; RELEASE forgetting")?;
            Err(error)
        }
    }
}

/// One song to delete: its id and its file.
pub struct Leaving {
    pub id: String,
    pub path: PathBuf,
}

/// Sends the files of [leaving] away with [throw] (the system's trash, or anything else in a
/// test), one at a time, and answers the ids of those that went: a file that would not go stays
/// in the library with everything of it.
pub fn throw_away(leaving: &[Leaving], throw: impl Fn(&PathBuf) -> Result<(), String>) -> (Vec<String>, Option<String>) {
    let mut gone = Vec::new();
    let mut failed = None;
    for song in leaving {
        match throw(&song.path) {
            Ok(()) => gone.push(song.id.clone()),
            Err(error) => {
                eprintln!("could not move {} to the trash: {error}", song.path.display());
                failed.get_or_insert(error);
            }
        }
    }
    (gone, failed)
}

/// The system's own trash: freedesktop's, the Recycle Bin, the Finder's.
pub fn to_trash(path: &PathBuf) -> Result<(), String> {
    trash::delete(path).map_err(|error| error.to_string())
}

/// Deletes [leaving] (deleteTracks): to the trash, then [before_forgetting] for those that went
/// (a copy's history moved to the copy kept, which a refusal must not have done), then what was
/// known of them let go of. Answers the ids that went.
pub fn delete_tracks(
    db: &Connection,
    leaving: &[Leaving],
    throw: impl Fn(&PathBuf) -> Result<(), String>,
    before_forgetting: impl FnOnce(&Connection, &[String]),
) -> (Vec<String>, Option<String>) {
    let (gone, failed) = throw_away(leaving, throw);
    if gone.is_empty() {
        return (gone, failed);
    }
    before_forgetting(db, &gone);
    if let Err(error) = forget_tracks(db, &gone) {
        eprintln!("could not let go of what was known of the songs deleted: {error}");
    }
    (gone, failed)
}

#[cfg(test)]
mod tests {
    use super::super::merge::tests::{data, dump, filled, same_tables};
    use super::*;

    /// What the phone lets go of when files are deleted, of the same made-up rows: everything
    /// of the song but its listens and skips, its places in lists taken out and the lists
    /// numbered again, a list's cover left without.
    #[test]
    fn lets_go_of_a_deleted_song_as_the_phone_does() {
        let data = data();
        let history = &data["history"];
        for case in history["forgotten"].as_array().unwrap() {
            let db = filled(history);
            let gone: Vec<String> = serde_json::from_value(case["gone"].clone()).unwrap();
            forget_tracks(&db, &gone).unwrap();
            same_tables(&dump(&db, history), &case["tables"], &format!("{gone:?}"));
        }
    }

    /// A made-up file in a folder of the test's own goes to the system's trash and is no longer
    /// where it was. Ignored: it puts a file in a trash (run it with HOME pointed at a folder of
    /// its own: the test binary itself, `HOME=/tmp/x target/…/jukebox_logic-… --ignored to_the_systems_trash`,
    /// cargo would look for its own home there too).
    #[test]
    #[ignore]
    fn moves_a_file_to_the_systems_trash() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("made up.mp3");
        std::fs::write(&file, b"made up").unwrap();
        to_trash(&file).unwrap();
        assert!(!file.exists());
        assert!(to_trash(&folder.path().join("never there.mp3")).is_err());
    }

    /// Files sent away one at a time, made-up files in a folder of the test's own and moved to
    /// another of its own in place of the trash: those that went are forgotten, the history of
    /// one moved first; one that would not go keeps everything.
    #[test]
    fn deletes_only_what_went() {
        let data = data();
        let history = &data["history"];
        let db = filled(history);
        let folder = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let one = folder.path().join("one.mp3");
        std::fs::write(&one, b"made up").unwrap();
        let leaving = vec![
            Leaving { id: "u:1".into(), path: one.clone() },
            Leaving { id: "u:3".into(), path: folder.path().join("not there.mp3") },
        ];
        let moved = std::cell::Cell::new(false);
        let (gone, failed) = delete_tracks(
            &db,
            &leaving,
            |path| std::fs::rename(path, bin.path().join(path.file_name().unwrap())).map_err(|e| e.to_string()),
            |db, gone| {
                assert_eq!(gone, ["u:1"]);
                super::super::merge::merge_songs(db, &[("u:1".into(), "u:2".into())], |_| true).unwrap();
                moved.set(true);
            },
        );
        assert_eq!(gone, ["u:1"]);
        assert!(failed.is_some() && moved.get());
        assert!(!one.exists() && bin.path().join("one.mp3").exists());
        let plays: i64 = db.query_row("SELECT count(*) FROM plays WHERE track_id = 'u:2'", [], |r| r.get(0)).unwrap();
        assert_eq!(plays, 3, "the copy kept has the listens of the one that went");
        let three: i64 = db.query_row("SELECT count(*) FROM track_files WHERE track_id = 'u:3'", [], |r| r.get(0)).unwrap();
        assert_eq!(three, 1, "a file that did not go is still written down");
    }
}

//! Where the app keeps what it keeps, in the places each system has for them: the database it
//! shares with the phone among the user's data (Linux: ~/.local/share/jukebox), the library's
//! cache among what can be thrown away (~/.cache/jukebox), and the music where the phone's
//! setting says (library:root), from the home folder as the phone's is from its storage.

use std::path::PathBuf;

use directories::{BaseDirs, ProjectDirs};
use rusqlite::{Connection, OptionalExtension};

fn project() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "Jukebox")
}

/// The home folder, which the music folder is under. JUKEBOX_HOME=<folder> puts another in its
/// place: a run that downloads (src/youtube) writing into a folder of its own and not the music.
pub fn home() -> PathBuf {
    if let Some(home) = std::env::var_os("JUKEBOX_HOME") {
        return PathBuf::from(home);
    }
    BaseDirs::new().map_or_else(|| PathBuf::from("."), |b| b.home_dir().to_path_buf())
}

/// JUKEBOX_DATA_DIR=<folder> keeps the database and the cache there instead: a run beside
/// another (a test, a second copy being worked on) that must not write into the same ones.
fn kept_apart() -> Option<PathBuf> {
    if let Some(apart) = std::env::var_os("JUKEBOX_DATA_DIR") {
        return Some(PathBuf::from(apart));
    }
    // A test never reaches the real database or the files beside it, whatever it forgets to
    // give itself (a record's menu set aside in the real one, but for a missing answer).
    #[cfg(any(test, feature = "testing"))]
    {
        let apart = std::env::temp_dir().join(format!("jukebox-tests-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&apart);
        return Some(apart);
    }
    #[allow(unreachable_code)]
    None
}

/// The database shared with the phone.
pub fn database() -> PathBuf {
    if let Some(apart) = kept_apart() {
        return apart.join("jukebox.db");
    }
    project().map_or_else(|| PathBuf::from("jukebox.db"), |p| p.data_dir().join("jukebox.db"))
}

/// Where the app keeps what it keeps for the user: beside the database.
pub fn data() -> PathBuf {
    if let Some(apart) = kept_apart() {
        return apart;
    }
    project().map_or_else(|| PathBuf::from("."), |p| p.data_dir().to_path_buf())
}

/// The covers the app keeps of its own, a backup's among them: `album-artwork` beside the
/// database, as the phone keeps them in its files (AlbumArtwork.kt).
pub fn artwork() -> PathBuf {
    data().join("album-artwork")
}

/// Discover's own files and the songs listened to and not kept, each in a folder named by its
/// job, beside the database: the phone keeps them in its `noBackupFilesDir/discover`, out of
/// the library and out of the backup (DiscoverFiles.kt).
pub fn discover_files() -> PathBuf {
    data().join("discover")
}

/// Where a backup being imported is unpacked, among what can be thrown away (the phone's
/// `backup-import` in its cache).
pub fn backup_staging() -> PathBuf {
    library_cache().parent().map_or_else(|| PathBuf::from("backup-import"), |cache| cache.join("backup-import"))
}

/// How one song gives way to the next (crossfade, the fades of a pause, a seek, a pressed
/// button), beside the database: the phone keeps them out of it too, in a file of their own the
/// player reads (TransitionStore's transitions.json, written the same way).
pub fn transitions() -> PathBuf {
    database().with_file_name("transitions.json")
}

/// The rest of what shapes the sound, beside the database in files of their own under the
/// phone's names, for the player to read: the equalizer's switch and bands and the tone beside
/// it (EffectsStore's effects.json), the effects (audio-effects.json), whether songs are evened
/// out (loudness.json) and what each file came to (loudness-gains.json, LoudnessStore).
pub const EQUALIZER_FILE: &str = "effects.json";
pub const EFFECTS_FILE: &str = "audio-effects.json";
pub const LOUDNESS_FILE: &str = "loudness.json";

pub fn effects() -> PathBuf {
    database().with_file_name(EQUALIZER_FILE)
}

pub fn audio_effects() -> PathBuf {
    database().with_file_name(EFFECTS_FILE)
}

pub fn loudness() -> PathBuf {
    database().with_file_name(LOUDNESS_FILE)
}

/// The music's speed and pitch (Nightcore, Slowed), kept as the phone keeps them out of the
/// database, in preferences of their own (MusicSpeed.kt's `jukebox.music`).
pub const MUSIC_FILE: &str = "music.json";

pub fn music_speed() -> PathBuf {
    database().with_file_name(MUSIC_FILE)
}

pub fn loudness_gains() -> PathBuf {
    database().with_file_name("loudness-gains.json")
}

/// Writes [body] to [path] whole, by way of a file beside it (`<name>.part`), so that a write
/// cut short leaves what was there rather than half a document that reads as nothing: the way
/// the phone writes each of its players' files.
pub fn write_whole(path: &std::path::Path, body: &str) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let part = path.with_file_name(name);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&part, body)?;
    std::fs::rename(&part, path)
}

/// Where each tape was left, beside the database: the phone's player keeps them out of it too,
/// in a file of their own (TapeStore's `jukebox.tapes.places`, the same JSON).
pub fn tape_places() -> PathBuf {
    database().with_file_name("tape-places.json")
}

/// The tapes' own switches beside them (the phone's `jukebox.tapes` preferences): going back a
/// little on being played again, and the rest a backup carries.
pub fn tape_settings() -> PathBuf {
    database().with_file_name("tapes.json")
}

/// The models lyrics are translated with, beside the database and out of the backup: the
/// phone's `noBackupFilesDir/translation-models` (Foxlet).
pub fn translation_models() -> PathBuf {
    data().join("translation-models")
}

/// What is said in each tape, as its captions have it, a file for each (the phone's
/// `filesDir/transcripts`, TapeTranscripts.kt).
pub fn transcripts() -> PathBuf {
    data().join("transcripts")
}

/// The library's cache, made again from the music when lost.
pub fn library_cache() -> PathBuf {
    if let Some(apart) = kept_apart() {
        return apart.join("cache").join("library.db");
    }
    project().map_or_else(|| PathBuf::from("library.db"), |p| p.cache_dir().join("library.db"))
}

/// Where the small covers are kept: beside the library's cache.
pub fn cache_folder() -> PathBuf {
    library_cache().parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

/// The music folder as the phone's `library:root` names it: a folder from the top of its
/// storage, here from the home folder. Unset, `Music/Jukebox`: the folder the phone offers a new
/// library.
pub fn root(shared: &Connection) -> String {
    shared
        .query_row("SELECT value FROM settings WHERE key = 'library:root'", [], |row| row.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .filter(|root| !root.trim().is_empty())
        .unwrap_or_else(|| "Music/Jukebox".into())
}

/// The music folder itself.
pub fn music(shared: &Connection) -> PathBuf {
    under(&home(), &root(shared))
}

/// A folder written as the phone writes it (`Music/Jukebox`, slashes between, perhaps one at
/// either end) under [home], a part at a time: joined whole, a leading slash would have thrown
/// the home folder away, and Windows would have kept the phone's slashes in its paths.
fn under(home: &std::path::Path, folder: &str) -> PathBuf {
    folder.split('/').filter(|part| !part.is_empty()).fold(home.to_path_buf(), |path, part| path.join(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_phones_folder_under_home() {
        let home = std::path::Path::new("home");
        let music = home.join("Music").join("Jukebox");
        assert_eq!(under(home, "Music/Jukebox"), music);
        assert_eq!(under(home, "/Music/Jukebox/"), music);
        assert_eq!(under(home, ""), home);
    }
}

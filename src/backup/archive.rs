//! A backup as a file (BackupArchive.kt on the phone): a zip holding one document,
//! `jukebox-backup.json`, and the pictures it refers to under `artwork/`.
//!
//! The file was chosen from anywhere and may have been made by anything, so an entry is taken
//! only if it is exactly one of the two things a backup holds, written only under a name with no
//! path in it, and only up to a size no real backup reaches. Everything else is passed over.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use super::format::{BACKUP_FILE, BackupError, not_a_backup};

pub(super) const PICTURES: &str = "artwork/";

/// A file name and nothing else: no folder, no way up out of one (NAME).
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-][A-Za-z0-9._-]{0,159}$").expect("a name"));

/// Far past anything real, and short of what would fill the memory (MOST_*).
const MOST_DOCUMENT: u64 = 128 * 1024 * 1024;
const MOST_PICTURE: u64 = 16 * 1024 * 1024;
const MOST_PICTURES: usize = 20_000;

/// That file could not be read (common.fileUnreadable), in the language in use.
pub fn not_opened() -> String {
    crate::words::part::<super::Said>("backup").unreadable.clone()
}

/// That backup is too large to read: the desktop's own word, the phone not refusing for size.
fn too_large() -> String {
    crate::words::own("backupTooLarge")
}

pub fn safe_name(name: &str) -> bool {
    NAME.is_match(name)
}

/// Reads the backup at [path], leaving its pictures in [into], and answers the document (read).
/// A picture too large, or too many of them, costs a cover and not the whole history.
pub fn read(path: &Path, into: &Path) -> Result<String, BackupError> {
    let file = File::open(path).map_err(|_| BackupError(not_opened()))?;
    // What is not a zip at all holds no document, as the phone's reader finds no entry in it.
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| BackupError(not_a_backup()))?;
    let mut document = None;
    let mut pictures = 0;
    for at in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(at) else { continue };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|name| name.into_owned()) else { continue };
        if name == BACKUP_FILE {
            let bytes = take(&mut entry, MOST_DOCUMENT).ok_or_else(|| BackupError(too_large()))?;
            document = Some(String::from_utf8_lossy(&bytes).into_owned());
        } else if let Some(plain) = name.strip_prefix(PICTURES)
            && safe_name(plain)
            && pictures < MOST_PICTURES
            && let Some(bytes) = take(&mut entry, MOST_PICTURE)
        {
            std::fs::write(into.join(plain), bytes).map_err(|_| BackupError(not_opened()))?;
            pictures += 1;
        }
    }
    document.ok_or_else(|| BackupError(not_a_backup()))
}

/// The rest of the entry, or nothing if it runs past [most]: counted as it is read, not taken
/// from the size the entry declares, which whoever made the archive wrote.
fn take(entry: &mut impl Read, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    entry.take(most + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// Moves the named pictures from [staging] into [home] (adoptBackupArtworkAsync): one already
/// there is left alone, covers being named after their contents; each lands whole or not at
/// all, through a file of its own beside it. The staging folder goes afterwards.
pub fn adopt(names: &[String], staging: &Path, home: &Path) {
    let _ = std::fs::create_dir_all(home);
    for (at, name) in names.iter().enumerate() {
        if !safe_name(name) {
            continue;
        }
        let from = staging.join(name);
        let to = home.join(name);
        if !from.is_file() || to.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            continue;
        }
        let temporary = home.join(format!("restored-{}-{at}.tmp", std::process::id()));
        if std::fs::copy(&from, &temporary).is_ok() {
            let _ = std::fs::rename(&temporary, &to);
        }
        let _ = std::fs::remove_file(&temporary);
    }
    let _ = std::fs::remove_dir_all(staging);
}

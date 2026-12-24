//! Pictures between devices (docs/sync-protocol.md §8.2): a cover chosen for a song or a list
//! travels as the SHA-256 of its picture's bytes, and the picture itself by that hash, asked
//! for with `get` where it is missing. Kept in the app's artwork folder under `<hash>.jpg`, so
//! that a hash asked for is a file found at once. A picture chosen here is kept under the hash of
//! what was picked (covers::picked), which is not its own: logging it puts a copy under its own
//! beside it (a hard link where the system has them).

use std::path::{Path, PathBuf};

use super::crypto;

/// The file picture [hash] is kept in.
pub fn picture_path(artwork: &Path, hash: &str) -> PathBuf {
    artwork.join(format!("{hash}.jpg"))
}

/// Whether [hash] can be a picture's: 64 hex digits, never a path.
pub fn is_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Picture [hash]'s `file://` address, none where it is not here.
pub fn picture_uri(artwork: &Path, hash: &str) -> Option<String> {
    let path = picture_path(artwork, hash);
    (is_hash(hash) && path.is_file()).then(|| url::Url::from_file_path(&path).ok().map(String::from)).flatten()
}

/// The hash of the picture at [uri] (a `file://` address the app keeps), a copy of it kept
/// under that hash in [artwork] so that it can be sent when asked for; none for an address
/// that is no file of the app's.
pub fn hash_of_picture(artwork: &Path, uri: &str) -> Option<String> {
    let path = url::Url::parse(uri).ok().filter(|url| url.scheme() == "file")?.to_file_path().ok()?;
    let bytes = std::fs::read(&path).ok()?;
    let hash = crypto::sha256_hex(&bytes);
    let kept = picture_path(artwork, &hash);
    if !kept.is_file() {
        let _ = std::fs::create_dir_all(artwork);
        if std::fs::hard_link(&path, &kept).is_err() {
            let _ = std::fs::write(&kept, &bytes);
        }
    }
    Some(hash)
}

/// A picture asked for ([hash], from byte [from]): its bytes from there on, none where it is not
/// here.
pub fn picture_from(artwork: &Path, hash: &str, from: u64) -> Option<Vec<u8>> {
    if !is_hash(hash) {
        return None;
    }
    let bytes = std::fs::read(picture_path(artwork, hash)).ok()?;
    Some(bytes.get(from as usize..).unwrap_or_default().to_vec())
}

/// The most of a file one `chunk` frame carries (§8.2).
pub const CHUNK: usize = 512 * 1024;

/// A picture being received: written to `<hash>.jpg.part` as its chunks come, renamed once whole
/// and its hash is its name.
pub fn received_chunk(artwork: &Path, hash: &str, at: u64, data: &[u8]) -> std::io::Result<()> {
    if !is_hash(hash) {
        return Err(std::io::Error::other("no picture's hash"));
    }
    std::fs::create_dir_all(artwork)?;
    write_at(&picture_path(artwork, hash).with_extension("jpg.part"), at, data)
}

/// A chunk received written into [part] at [at]: a part begun again from nothing where [at] is
/// nought, else written on where the last left off (§8.2, resuming). Pictures and songs alike.
pub fn write_at(part: &Path, at: u64, data: &[u8]) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let mut file = std::fs::OpenOptions::new().create(true).write(true).truncate(at == 0).open(part)?;
    file.seek(SeekFrom::Start(at))?;
    file.write_all(data)
}

/// The picture whole: kept under its name if what came is what was asked for; true if it is.
pub fn received_whole(artwork: &Path, hash: &str) -> bool {
    if !is_hash(hash) {
        return false;
    }
    let part = picture_path(artwork, hash).with_extension("jpg.part");
    let good = std::fs::read(&part).is_ok_and(|bytes| crypto::sha256_hex(&bytes) == hash);
    if good {
        good && std::fs::rename(&part, picture_path(artwork, hash)).is_ok()
    } else {
        let _ = std::fs::remove_file(&part);
        false
    }
}

/// How much of picture [hash] is here already, to go on from (§8.2, resuming).
pub fn received_so_far(artwork: &Path, hash: &str) -> u64 {
    std::fs::metadata(picture_path(artwork, hash).with_extension("jpg.part")).map_or(0, |m| m.len())
}

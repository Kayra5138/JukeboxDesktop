//! A song's fingerprint (docs/sync-protocol.md §4): its file's size, its length in whole
//! seconds, and the SHA-256 of the file's last 64 KiB once the tags at its end (ID3v1, then
//! APEv2) are taken off, since editing a title rewrites those and the file's start, not the
//! music's end.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much of the end is hashed.
pub const TAIL: usize = 64 * 1024;
/// Enough of the end to hold the tail and the tags after it: ID3v1's 128 bytes and an APEv2
/// tag, which is rarely more than a few KiB (a cover in one is read whole, below).
const READ_END: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint {
    pub size: u64,
    pub dur_s: i64,
    pub tail: String,
}

/// How many bytes at the end of [data] are tags: an ID3v1 block (the last 128 bytes starting
/// `TAG`), then an APEv2 tag (a 32-byte footer starting `APETAGEX`, whose little-endian size at
/// 12 counts its items and the footer, and a header of 32 more where bit 31 of the flags at 20
/// says there is one).
pub fn tags_at_end(data: &[u8]) -> usize {
    let mut end = data.len();
    if end >= 128 && &data[end - 128..end - 125] == b"TAG" {
        end -= 128;
    }
    if end >= 32 && &data[end - 32..end - 24] == b"APETAGEX" {
        let footer = &data[end - 32..end];
        let size = u32::from_le_bytes(footer[12..16].try_into().unwrap()) as usize;
        let flags = u32::from_le_bytes(footer[20..24].try_into().unwrap());
        let whole = size + if flags & 0x8000_0000 != 0 { 32 } else { 0 };
        end = end.saturating_sub(whole);
    }
    data.len() - end
}

/// The tail's hash of [data], the end of a file (or all of it).
pub fn tail_of(data: &[u8]) -> String {
    let kept = &data[..data.len() - tags_at_end(data)];
    super::crypto::sha256_hex(&kept[kept.len().saturating_sub(TAIL)..])
}

/// The fingerprint of the file at [path], [dur_s] long. Only its end is read, unless its tags
/// there are larger than that.
pub fn of_file(path: &Path, dur_s: i64) -> std::io::Result<Fingerprint> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut read_from = size.saturating_sub(READ_END);
    loop {
        file.seek(SeekFrom::Start(read_from))?;
        let mut end = Vec::with_capacity((size - read_from) as usize);
        file.by_ref().take(size - read_from).read_to_end(&mut end)?;
        // Read again from further back while the tags leave less than the tail before them.
        if read_from > 0 && end.len() - tags_at_end(&end) < TAIL {
            read_from = read_from.saturating_sub(READ_END * 4);
            continue;
        }
        return Ok(Fingerprint { size, dur_s, tail: tail_of(&end) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::crypto::from_hex;
    use crate::sync::vectors;

    fn body() -> Vec<u8> {
        (0..200_000u32).map(|i| ((i * 7 + 3) % 256) as u8).collect()
    }

    /// Each of the vectors' files hashes to its tail, its tags off, read whole or from a file.
    #[test]
    fn fingerprints_as_the_vectors_do() {
        let f = &vectors()["fingerprint"];
        let body = body();
        let with = |name: &str| [body.clone(), from_hex(f[name]["appended_hex"].as_str().unwrap()).unwrap()].concat();
        let cases = [
            ("body", body.clone()),
            ("with_id3v1", with("with_id3v1")),
            ("with_apev2_and_header", with("with_apev2_and_header")),
            ("with_apev2_then_id3v1", with("with_apev2_then_id3v1")),
            ("shorter_than_64k", body[..1000].to_vec()),
        ];
        let folder = tempfile::tempdir().unwrap();
        for (name, data) in cases {
            assert_eq!(data.len() as u64, f[name]["size"].as_u64().unwrap(), "{name}");
            assert_eq!(tail_of(&data), f[name]["tail"], "{name}");
            let path = folder.path().join(name);
            std::fs::write(&path, &data).unwrap();
            let print = of_file(&path, 187).unwrap();
            assert_eq!((print.size, print.tail.as_str()), (data.len() as u64, f[name]["tail"].as_str().unwrap()), "{name}");
        }
    }
}

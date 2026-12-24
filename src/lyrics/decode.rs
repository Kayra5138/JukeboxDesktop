//! The bytes of a lyrics file as its text: the phone's decode.ts, rule for rule. A `.lrc` says
//! nothing of what it is written in: UTF-8 with or without the mark Windows tools put at its
//! front, UTF-16 from Notepad, an old Western code page. Those are read; the double-byte code
//! pages many Chinese and Japanese files were saved in are refused rather than guessed at, a
//! screen of the wrong characters being worse than LRCLIB's words.
//!
//! By hand, as the phone's is, rather than with encoding_rs: every rule here is one of the
//! phone's, and the tests hold them to its answers.

/// UTF-8, strictly: none at the first byte that cannot be part of it (utf8).
fn utf8(bytes: &[u8]) -> Option<String> {
    // Rust's own reading refuses exactly what the phone's does: overlong forms, surrogates,
    // anything past the last code point, a sequence cut short.
    std::str::from_utf8(bytes).ok().map(String::from)
}

/// UTF-16 either way round; a last odd byte is left out, as the phone's loop leaves it.
fn utf16(bytes: &[u8], little_endian: bool) -> Option<String> {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| if little_endian { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) })
        .collect();
    // A half of a pair standing alone is kept by JavaScript and cannot be by Rust: such a file
    // is not text worth showing.
    String::from_utf16(&units).ok()
}

/// Windows-1252's own characters in 0x80–0x9F; the rest of its upper half is Latin-1.
const CP1252: [(u8, char); 27] = [
    (0x80, '\u{20ac}'), (0x82, '\u{201a}'), (0x83, '\u{0192}'), (0x84, '\u{201e}'), (0x85, '\u{2026}'),
    (0x86, '\u{2020}'), (0x87, '\u{2021}'), (0x88, '\u{02c6}'), (0x89, '\u{2030}'), (0x8a, '\u{0160}'),
    (0x8b, '\u{2039}'), (0x8c, '\u{0152}'), (0x8e, '\u{017d}'), (0x91, '\u{2018}'), (0x92, '\u{2019}'),
    (0x93, '\u{201c}'), (0x94, '\u{201d}'), (0x95, '\u{2022}'), (0x96, '\u{2013}'), (0x97, '\u{2014}'),
    (0x98, '\u{02dc}'), (0x99, '\u{2122}'), (0x9a, '\u{0161}'), (0x9b, '\u{203a}'), (0x9c, '\u{0153}'),
    (0x9e, '\u{017e}'), (0x9f, '\u{0178}'),
];

fn cp1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&byte| CP1252.iter().find(|(b, _)| *b == byte).map_or(char::from(byte), |(_, c)| *c))
        .collect()
}

/// Whether bytes that are not UTF-8 look like a double-byte code page (looksDoubleByte): most
/// bytes above 0x7F standing in pairs or longer runs, where a Western file's stand alone.
fn looks_double_byte(bytes: &[u8]) -> bool {
    let mut high = 0;
    let mut paired = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte < 0x80 {
            continue;
        }
        high += 1;
        let before = index > 0 && bytes[index - 1] >= 0x80;
        let after = bytes.get(index + 1).is_some_and(|&next| next >= 0x80);
        if before || after {
            paired += 1;
        }
    }
    high > 0 && paired as f64 / high as f64 > 0.5
}

/// Which way round UTF-16 with no mark at its front is (bareUtf16): little-endian, big-endian,
/// or none where it does not look like UTF-16 at all.
fn bare_utf16(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 4 || bytes.len() % 2 != 0 {
        return None;
    }
    if !bytes[..bytes.len() - 1].contains(&0) {
        return None;
    }
    let pairs = bytes.len() / 2;
    let even = bytes.chunks_exact(2).filter(|pair| pair[0] == 0).count();
    let odd = bytes.chunks_exact(2).filter(|pair| pair[1] == 0).count();
    let share = |count: usize| count as f64 / pairs as f64;
    if share(odd) > 0.3 && share(even) < 0.05 {
        Some(true)
    } else if share(even) > 0.3 && share(odd) < 0.05 {
        Some(false)
    } else {
        None
    }
}

/// The text of a lyrics file, or none where it cannot be read as text (decodeLyricsFile).
pub fn decode_lyrics_file(bytes: &[u8]) -> Option<String> {
    let text = match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => utf8(rest),
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        _ => match bare_utf16(bytes) {
            Some(little) => utf16(bytes, little),
            None => utf8(bytes).or_else(|| (!looks_double_byte(bytes)).then(|| cp1252(bytes))),
        },
    }?;
    // A stray nought at the very end is how some tools finish a file; anywhere else, or any
    // other control character, and this was never text.
    let text = text.trim_end_matches('\0');
    let control = |c: char| matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{e}'..='\u{1f}');
    if text.chars().any(control) {
        return None;
    }
    Some(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own reading of made-up files in every encoding it knows, and of bytes that
    /// are no text (data/lyrics.json).
    #[test]
    fn reads_files_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/lyrics.json")).unwrap();
        for case in data["decoded"].as_array().unwrap() {
            let bytes: Vec<u8> = case["bytes"].as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect();
            assert_eq!(decode_lyrics_file(&bytes).as_deref(), case["text"].as_str(), "{bytes:?}");
        }
    }
}

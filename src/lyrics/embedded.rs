//! The words a file carries for its own song, as the phone's native jukebox_lyrics.cpp reads
//! them with TagLib, here with lofty: by the name each format gives them, everything found
//! handed over in the order found, nothing decided (local.rs decides, as local.ts does).
//!
//!   MP3 ........ SYLT, the timed frame, then USLT and the text fields in the ID3v2 tag, then
//!                "Lyrics" in an APE tag, each tag asked on its own
//!   FLAC, Ogg .. LYRICS, UNSYNCEDLYRICS and SYNCEDLYRICS in the comments
//!   M4A ........ the ©lyr atom
//!   APE, MPC,
//!   WavPack .... "Lyrics" in the APE tag

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::Path;

use lofty::ape::ApeTag;
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType};
use lofty::id3::v2::{Frame, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame, TimestampFormat};
use lofty::mp4::{AtomData, AtomIdent};
use lofty::ogg::tag::VorbisComments;
use lofty::probe::Probe;
use lofty::tag::ItemValue;

use super::local::Report;

/// The names a field of words goes by, in the order reported (NAMES): TagLib gives every
/// format's own name for lyrics as LYRICS, and the comments of FLAC and Ogg as written.
const NAMES: [&str; 4] = ["LYRICS", "UNSYNCEDLYRICS", "UNSYNCED LYRICS", "SYNCEDLYRICS"];

/// A tag's fields as TagLib's PropertyMap holds them: by name, in capitals, in the order found.
type Fields = Vec<(String, String)>;

/// The fields of words among [fields], in the order the phone reports them (wordsIn): the
/// plain names first, then a USLT with a description of its own (`LYRICS:English`), by name.
fn words_in(fields: &Fields, report: &mut Report) {
    for name in NAMES {
        for (key, value) in fields {
            if key == name && !value.is_empty() {
                report.push(("text".into(), value.clone()));
            }
        }
    }
    let mut described: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (key, value) in fields {
        if key.starts_with("LYRICS:") && !value.is_empty() {
            described.entry(key).or_default().push(value);
        }
    }
    for value in described.into_values().flatten() {
        report.push(("text".into(), value.to_string()));
    }
}

fn id3v2_fields(tag: &Id3v2Tag) -> Fields {
    let mut fields = Fields::new();
    for frame in tag {
        match frame {
            Frame::UnsynchronizedText(words) => {
                let key = if words.description.is_empty() {
                    "LYRICS".to_string()
                } else {
                    format!("LYRICS:{}", words.description.to_uppercase())
                };
                fields.push((key, words.content.to_string()));
            }
            Frame::UserText(field) => fields.push((field.description.to_uppercase(), field.content.to_string())),
            _ => {}
        }
    }
    fields
}

/// The first SYLT frame that is words timed in milliseconds, an entry a line as "milliseconds,
/// a tab, the text", the text as it is (timedIn): a karaoke tagger's line breaks are kept for
/// the lines to be put back together. Timed in MPEG frames, it is read as having no timed words.
fn timed_in(tag: &Id3v2Tag, report: &mut Report) {
    for frame in tag {
        let Frame::Binary(binary) = frame else { continue };
        if frame.id_str() != "SYLT" {
            continue;
        }
        let Ok(timed) = SynchronizedTextFrame::parse(&binary.data, frame.flags()) else { continue };
        if timed.timestamp_format != TimestampFormat::MS
            || !matches!(
                timed.content_type,
                SyncTextContentType::Lyrics | SyncTextContentType::TextTranscription | SyncTextContentType::Other
            )
            || timed.content.is_empty()
        {
            continue;
        }
        for (ms, text) in &timed.content {
            report.push(("sylt".into(), format!("{ms}\t{text}")));
        }
        return;
    }
}

fn vorbis_fields(comments: &VorbisComments) -> Fields {
    comments.items().map(|(key, value)| (key.to_uppercase(), value.to_string())).collect()
}

fn ape_fields(tag: &ApeTag) -> Fields {
    tag.into_iter()
        .filter_map(|item| match item.value() {
            ItemValue::Text(text) => Some((item.key().to_uppercase(), text.clone())),
            _ => None,
        })
        .collect()
}

/// What the file at [path] says of its words, none where it cannot be read (readLyrics).
pub fn read(path: &Path) -> Option<Report> {
    let probe = Probe::new(BufReader::new(File::open(path).ok()?)).guess_file_type().ok()?;
    let kind = probe.file_type()?;
    let mut reader = probe.into_inner();
    reader.seek(SeekFrom::Start(0)).ok()?;
    // Without the length and the rest: only the tags are wanted.
    let options = ParseOptions::new().read_properties(false);
    let mut report = Report::new();
    match kind {
        FileType::Mpeg => {
            let file = lofty::mpeg::MpegFile::read_from(&mut reader, options).ok()?;
            // Each tag asked separately: words in an APE tag behind an ID3v2 tag with only a
            // title in it would otherwise never be seen.
            if let Some(tag) = file.id3v2() {
                timed_in(tag, &mut report);
                words_in(&id3v2_fields(tag), &mut report);
            }
            if let Some(tag) = file.ape() {
                words_in(&ape_fields(tag), &mut report);
            }
        }
        FileType::Flac => {
            let file = lofty::flac::FlacFile::read_from(&mut reader, options).ok()?;
            match (file.vorbis_comments(), file.id3v2()) {
                (Some(comments), _) => words_in(&vorbis_fields(comments), &mut report),
                (None, Some(tag)) => words_in(&id3v2_fields(tag), &mut report),
                _ => {}
            }
        }
        FileType::Vorbis => {
            let file = lofty::ogg::VorbisFile::read_from(&mut reader, options).ok()?;
            words_in(&vorbis_fields(file.vorbis_comments()), &mut report);
        }
        FileType::Opus => {
            let file = lofty::ogg::OpusFile::read_from(&mut reader, options).ok()?;
            words_in(&vorbis_fields(file.vorbis_comments()), &mut report);
        }
        FileType::Speex => {
            let file = lofty::ogg::SpeexFile::read_from(&mut reader, options).ok()?;
            words_in(&vorbis_fields(file.vorbis_comments()), &mut report);
        }
        FileType::Mp4 => {
            let file = lofty::mp4::Mp4File::read_from(&mut reader, options).ok()?;
            let lyrics = file.ilst().and_then(|ilst| ilst.get(&AtomIdent::Fourcc(*b"\xa9lyr")));
            let fields: Fields = lyrics
                .into_iter()
                .flat_map(|atom| atom.data())
                .filter_map(|data| match data {
                    AtomData::UTF8(text) | AtomData::UTF16(text) => Some(("LYRICS".to_string(), text.clone())),
                    _ => None,
                })
                .collect();
            words_in(&fields, &mut report);
        }
        FileType::Ape => {
            let file = lofty::ape::ApeFile::read_from(&mut reader, options).ok()?;
            words_in(&file.ape().map(ape_fields).unwrap_or_default(), &mut report);
        }
        FileType::Mpc => {
            let file = lofty::musepack::MpcFile::read_from(&mut reader, options).ok()?;
            words_in(&file.ape().map(ape_fields).unwrap_or_default(), &mut report);
        }
        FileType::WavPack => {
            let file = lofty::wavpack::WavPackFile::read_from(&mut reader, options).ok()?;
            words_in(&file.ape().map(ape_fields).unwrap_or_default(), &mut report);
        }
        FileType::Wav => {
            let file = lofty::iff::wav::WavFile::read_from(&mut reader, options).ok()?;
            words_in(&file.id3v2().map(id3v2_fields).unwrap_or_default(), &mut report);
        }
        FileType::Aiff => {
            let file = lofty::iff::aiff::AiffFile::read_from(&mut reader, options).ok()?;
            words_in(&file.id3v2().map(id3v2_fields).unwrap_or_default(), &mut report);
        }
        _ => return None,
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::id3::v2::{SynchronizedTextFrame, UnsynchronizedTextFrame};
    use lofty::TextEncoding;
    use lofty::tag::TagExt;

    /// A made-up MP3 with words in it as a tagger leaves them: a timed SYLT frame, a USLT, and
    /// a USLT with a description of its own; read back in the phone's order.
    #[test]
    fn reads_the_words_an_mp3_carries() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.mp3");
        // One silent MPEG frame is enough of an MP3 for its tag to be read.
        let mut frame = vec![0xff, 0xfb, 0x90, 0x64];
        frame.resize(417, 0);
        std::fs::write(&path, &frame).unwrap();
        let mut tag = Id3v2Tag::default();
        let timed = SynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            TimestampFormat::MS,
            SyncTextContentType::Lyrics,
            None,
            vec![(1000, "Made up".into()), (2500, "and timed".into())],
        );
        let bytes = timed.as_bytes(WriteOptions::default()).unwrap();
        tag.insert(Frame::Binary(lofty::id3::v2::BinaryFrame::new(
            lofty::id3::v2::FrameId::Valid("SYLT".into()),
            bytes,
        )));
        tag.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            String::from("Second"),
            String::from("described words"),
        )));
        tag.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            String::new(),
            String::from("plain words"),
        )));
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let said = read(&path).unwrap();
        let said: Vec<(&str, &str)> = said.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            said,
            [("sylt", "1000\tMade up"), ("sylt", "2500\tand timed"), ("text", "plain words"), ("text", "described words")]
        );
    }
}

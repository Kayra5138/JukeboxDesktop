//! Writing what the app shows for a song into the song's own file, only because somebody pressed
//! the button that says so (the phone's lib/filetags and its native TagWriter, TagCheck, Sound
//! and jukebox_tags.cpp). Everything else the app knows it keeps in its database.
//!
//! What goes in is decided first, where it can be tested ([details_for], [decline], [line_for]:
//! plan.ts). The writing is as careful as the phone's, with lofty where the phone has TagLib:
//! the file is copied beside itself, the copy is written, read back and held to what was asked
//! and to everything that was not ([verify]), and the sound in it is compared byte for byte with
//! the original's without lofty ([Layout]); only then is the copy put in the original's place,
//! in one rename. Anything going wrong before that leaves the original as it was, and says so.
//! MP3's ID3v2 tag keeps its version (a car stereo reads v2.3 and nothing later) and FLAC's
//! comments and pictures are edited, never rebuilt: only what differs is written, and what is
//! not the app's is left alone.

use std::borrow::Cow;
use std::fs::File;
use std::path::{Path, PathBuf};

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile;
use lofty::flac::FlacFile;
use lofty::id3::v1::{GENRES, Id3v1Tag};
use lofty::id3::v2::{AttachedPictureFrame, Frame, FrameId, Id3v2Tag, Id3v2Version, TextInformationFrame, TimestampFrame};
use lofty::mpeg::MpegFile;
use lofty::ogg::OggPictureStorage;
use lofty::ogg::tag::VorbisComments;
use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};
use lofty::tag::items::Timestamp;
use lofty::tag::{Accessor, TagExt};
use lofty::TextEncoding;

use super::words::{listed, put, reason, words};

/// A name a file can be written by (WRITABLE): MP3 and FLAC, which a music library is made of.
pub fn writable(filename: Option<&str>) -> bool {
    filename.is_some_and(|name| {
        let lower = name.to_lowercase();
        lower.ends_with(".mp3") || lower.ends_with(".flac")
    })
}

/// What may be put in a file; what is left out is kept as the file has it (FileDetails).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FileDetails {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub track: Option<i64>,
    pub disc: Option<i64>,
    /// The `file://` address of a cover the app has saved.
    pub cover: Option<String>,
}

impl FileDetails {
    fn empty(&self) -> bool {
        *self == FileDetails::default()
    }
}

/// What the app shows for a song, as far as a file can hold it.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub tags: Vec<String>,
    pub year: Option<f64>,
    pub track_number: Option<f64>,
    pub disc_number: Option<f64>,
}

/// What to write for a song: what the app shows for it, its first tag as the genre, a cover
/// only where it is one the app has saved; a field with nothing in it left out, never blanked
/// (detailsFor).
pub fn details_for(shown: &Shown, cover: Option<&str>) -> FileDetails {
    let text = |value: Option<&str>| value.map(crate::text::trim_js).filter(|t| !t.is_empty()).map(String::from);
    let count = |value: Option<f64>| value.filter(|n| n.fract() == 0. && *n > 0.).map(|n| n as i64);
    FileDetails {
        title: text(Some(&shown.title)),
        artist: text(shown.artist.as_deref()),
        album: text(shown.album.as_deref()),
        album_artist: text(shown.album_artist.as_deref()),
        genre: text(shown.tags.first().map(String::as_str)),
        year: count(shown.year),
        track: count(shown.track_number),
        disc: count(shown.disc_number),
        cover: cover.filter(|c| c.starts_with("file://")).map(String::from),
    }
}

/// What became of one file (FileWrite).
#[derive(Clone, Debug, PartialEq)]
pub enum FileWrite {
    Written(Vec<&'static str>),
    Unchanged,
    SkippedFormat,
    SkippedPlaying,
    Failed(String),
}

/// What is known before a file is touched: none where it can be tried (decline). The song
/// playing is left alone: the player is reading it.
pub fn decline(filename: Option<&str>, id: &str, playing: Option<&str>) -> Option<FileWrite> {
    if !writable(filename) {
        return Some(FileWrite::SkippedFormat);
    }
    (playing == Some(id)).then_some(FileWrite::SkippedPlaying)
}

/// One file's outcome, as a line to show under the button (lineFor).
pub fn line_for(result: &FileWrite) -> String {
    let w = words();
    match result {
        FileWrite::Written(changed) if changed.is_empty() => w.written_nothing.clone(),
        FileWrite::Written(changed) => {
            let names: Vec<String> =
                changed.iter().map(|name| w.field_names.get(*name).cloned().unwrap_or_else(|| name.to_string())).collect();
            put(&w.written, &[("list", &listed(&names))])
        }
        FileWrite::Unchanged => w.unchanged.clone(),
        FileWrite::SkippedFormat => w.skipped_format.clone(),
        FileWrite::SkippedPlaying => w.skipped_playing.clone(),
        FileWrite::Failed(why) => put(&w.failed, &[("reason", why)]),
    }
}

/// A run of files, in a sentence or two (summarise, tally): only what happened is said, a run with
/// no failures not saying that none failed.
pub fn summarise(results: &[FileWrite]) -> String {
    let summary = &words().summary;
    let count = |kind: fn(&FileWrite) -> bool| results.iter().filter(|r| kind(r)).count() as i64;
    let parts: Vec<String> = [
        (count(|r| matches!(r, FileWrite::Written(_))), &summary.written),
        (count(|r| *r == FileWrite::Unchanged), &summary.unchanged),
        (count(|r| matches!(r, FileWrite::SkippedFormat | FileWrite::SkippedPlaying)), &summary.skipped),
        (count(|r| matches!(r, FileWrite::Failed(_))), &summary.failed),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, said)| said.say(n))
    .collect();
    if parts.is_empty() { summary.nothing.clone() } else { parts.join(&summary.between) }
}

/// The largest picture put in a file (LARGEST_COVER).
const LARGEST_COVER: u64 = 8 * 1024 * 1024;

/// A refusal, by the native side's name for why: the file not touched.
struct Refusal(String);

fn refused(name: &str) -> Refusal {
    Refusal(reason(name))
}

/// Writes [details] into the file at [path], the cover at its `file://` address if there is one
/// (TagWriter.write). Never panics for anything a file can do: the answer says what became of it.
pub fn write(path: &Path, details: &FileDetails) -> FileWrite {
    let copy = working_copy(path);
    let result = write_through(path, &copy, details);
    let _ = std::fs::remove_file(&copy);
    match result {
        Ok(result) => result,
        Err(Refusal(why)) => FileWrite::Failed(put(&reason("untouched"), &[("1", &why)])),
    }
}

/// The copy worked on, beside the original so that putting it in its place is one rename, and
/// hidden there for the moment it exists.
fn working_copy(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.jukebox-writing"))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Mp3,
    Flac,
}

/// The kind of file by what is in it, not by its name: FLAC first, as one with an ID3 tag
/// stuck to its front begins as an MP3 does (formatOf).
fn kind_of(bytes: &[u8]) -> Option<Kind> {
    let at = past_id3v2(bytes);
    if bytes.get(at..at + 4) == Some(b"fLaC") {
        return Some(Kind::Flac);
    }
    let sync = bytes.get(at..at + 2).is_some_and(|b| b[0] == 0xff && b[1] & 0xe0 == 0xe0);
    (sync || at > 0).then_some(Kind::Mp3)
}

struct Cover {
    data: Vec<u8>,
    mime: MimeType,
}

fn cover_of(address: &str) -> Result<Cover, Refusal> {
    let path = url::Url::parse(address).ok().and_then(|url| url.to_file_path().ok()).ok_or_else(|| refused("cover_missing"))?;
    let size = std::fs::metadata(&path).map_err(|_| refused("cover_missing"))?.len();
    if size > LARGEST_COVER {
        return Err(refused("cover_too_large"));
    }
    let data = std::fs::read(&path).map_err(|_| refused("cover_missing"))?;
    let mime = match data.get(..4) {
        Some([0x89, b'P', b'N', b'G']) => MimeType::Png,
        Some([0xff, 0xd8, 0xff, _]) => MimeType::Jpeg,
        _ => return Err(refused("cover_unreadable")),
    };
    Ok(Cover { data, mime })
}

fn write_through(path: &Path, copy: &Path, details: &FileDetails) -> Result<FileWrite, Refusal> {
    let cover = details.cover.as_deref().map(cover_of).transpose()?;
    if details.empty() && cover.is_none() {
        return Ok(FileWrite::Unchanged);
    }
    let original = std::fs::read(path).map_err(|_| refused("not_opened"))?;
    let Some(kind) = kind_of(&original) else { return Ok(FileWrite::SkippedFormat) };
    std::fs::write(copy, &original).map_err(|_| refused("cache"))?;
    if std::fs::metadata(copy).map(|m| m.len()).ok() != Some(original.len() as u64) {
        return Err(refused("copy_incomplete"));
    }

    let before = report(copy, kind)?;
    let changed = match kind {
        Kind::Mp3 => write_mp3(copy, details, cover.as_ref(), before.id3v2 == 3)?,
        Kind::Flac => write_flac(copy, details, cover.as_ref())?,
    };
    if changed.is_empty() {
        return Ok(FileWrite::Unchanged);
    }
    let after = report(copy, kind)?;
    let picture = cover.as_ref().map(|c| picture_line(PictureType::CoverFront, &c.data));
    if let Some(why) = verify(&before, &after, details, &changed, picture.as_deref()) {
        return Err(Refusal(why));
    }
    let made = std::fs::read(copy).map_err(|_| refused("copy_not_read_back"))?;
    if let Some(why) = complaint(kind, &original, &made) {
        return Err(refused(why));
    }

    // The original once more as it was copied: changed meanwhile, it is not ours to replace.
    if std::fs::read(path).ok().as_deref() != Some(&original[..]) {
        return Err(refused("not_opened_for_writing"));
    }
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(copy, meta.permissions());
    }
    std::fs::rename(copy, path).map_err(|_| refused("denied"))?;
    Ok(FileWrite::Written(changed))
}

// ---- what a file says (the native side's report) ----

/// What a file says about itself, as far as writing it is concerned (TagReport): its kind and
/// sound, the details the app writes, its pictures, and a fingerprint of everything else.
#[derive(Clone, Debug, PartialEq, Default)]
struct Report {
    length_ms: u128,
    sample_rate: u32,
    channels: u8,
    id3v2: u8,
    id3v1: bool,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    genre: String,
    year: i64,
    track: i64,
    disc: i64,
    pictures: Vec<String>,
    others: Vec<String>,
}

/// A picture as a report names it: what it is of, how big, its fingerprint (pictureLine).
fn picture_line(kind: PictureType, data: &[u8]) -> String {
    let fingerprint = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    format!("{}:{}:{fingerprint:x}", kind.as_u8(), data.len())
}

/// The whole number a field starts with, as TagLib's toInt reads `3/12`.
fn leading_number(text: &str) -> i64 {
    let digits: String = text.trim().chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

fn open(path: &Path) -> Result<File, Refusal> {
    File::open(path).map_err(|_| refused("not_opened"))
}

fn report(path: &Path, kind: Kind) -> Result<Report, Refusal> {
    let options = ParseOptions::new().read_properties(true);
    match kind {
        Kind::Mp3 => {
            let file = MpegFile::read_from(&mut open(path)?, options).map_err(|_| refused("not_mp3"))?;
            let properties = file.properties();
            let mut report = Report {
                length_ms: properties.duration().as_millis(),
                sample_rate: properties.sample_rate(),
                channels: properties.channels(),
                id3v1: file.id3v1().is_some(),
                ..Report::default()
            };
            if let Some(tag) = file.id3v2() {
                report.id3v2 = match tag.original_version() {
                    Id3v2Version::V2 => 2,
                    Id3v2Version::V3 => 3,
                    Id3v2Version::V4 => 4,
                };
                id3v2_report(tag, &mut report);
            }
            Ok(report)
        }
        Kind::Flac => {
            let file = FlacFile::read_from(&mut open(path)?, options).map_err(|_| refused("not_flac"))?;
            let properties = file.properties();
            let mut report = Report {
                length_ms: properties.duration().as_millis(),
                sample_rate: properties.sample_rate(),
                channels: properties.channels(),
                ..Report::default()
            };
            if let Some(comments) = file.vorbis_comments() {
                let field = |key: &str| comments.get_all(key).collect::<Vec<_>>().join(" ");
                report.title = field("TITLE");
                report.artist = field("ARTIST");
                report.album = field("ALBUM");
                report.album_artist = field("ALBUMARTIST");
                report.genre = field("GENRE");
                report.year = leading_number(&field("DATE").chars().take(4).collect::<String>());
                report.track = leading_number(&field("TRACKNUMBER"));
                report.disc = leading_number(&field("DISCNUMBER"));
                report.others = comments
                    .items()
                    .filter(|(key, _)| !FLAC_FIELDS.contains(&key.to_uppercase().as_str()))
                    .map(|(key, value)| format!("{key}:{value}"))
                    .collect();
                report.others.sort();
            }
            report.pictures = file.pictures().iter().map(|(picture, _)| picture_line(picture.pic_type(), picture.data())).collect();
            Ok(report)
        }
    }
}

// ---- MP3 ----

/// The frames this writes; everything else in a tag is somebody else's (OWN_FRAMES).
const OWN_FRAMES: &[&str] = &["TIT2", "TPE1", "TPE2", "TALB", "TCON", "TDRC", "TDAT", "TIME", "TRCK", "TPOS", "TYER", "APIC"];

fn id(name: &'static str) -> FrameId<'static> {
    FrameId::Valid(Cow::Borrowed(name))
}

fn values(tag: &Id3v2Tag, name: &'static str) -> Vec<String> {
    tag.get_texts(&id(name)).map(|texts| texts.map(String::from).collect()).unwrap_or_default()
}

fn text_of(tag: &Id3v2Tag, name: &'static str) -> String {
    values(tag, name).join(" ")
}

fn id3v2_report(tag: &Id3v2Tag, report: &mut Report) {
    report.title = text_of(tag, "TIT2");
    report.artist = text_of(tag, "TPE1");
    report.album = text_of(tag, "TALB");
    report.album_artist = text_of(tag, "TPE2");
    report.genre = tag.genre().map(|g| g.into_owned()).unwrap_or_default();
    report.year = tag.date().map_or(0, |date| i64::from(date.year));
    report.track = leading_number(&text_of(tag, "TRCK"));
    report.disc = leading_number(&text_of(tag, "TPOS"));
    for frame in tag.into_iter() {
        let name = frame.id_str();
        match frame {
            Frame::Picture(picture) => report.pictures.push(picture_line(picture.picture.pic_type(), picture.picture.data())),
            _ if OWN_FRAMES.contains(&name) => {}
            other => report.others.push(format!("{name}:{other:?}")),
        }
    }
    // As a set: a tag written again keeps its frames, not always in their order
    // (a song's details refused for a copy with "details the original did not", its TSSE moved
    // from first to last).
    report.others.sort();
}

/// Whether several values already amount to what is asked for: the first alone, or any of the
/// usual ways of flattening a list (says).
fn says(values: &[String], wanted: &str) -> bool {
    if values.is_empty() {
        return false;
    }
    values[0] == wanted || [" ", "/", " / ", ", ", "; ", ";", " & "].iter().any(|between| values.join(between) == wanted)
}

/// Latin-1 where the text fits in it, which the oldest player reads; else UTF-8 in a v2.4 tag
/// and UTF-16 in a v2.3 one, which has no UTF-8 (putText).
fn put_text(tag: &mut Id3v2Tag, name: &'static str, value: &str, v23: bool) {
    let _ = tag.remove(&id(name)).count();
    let latin = value.chars().all(|c| (c as u32) < 0x100);
    let encoding = if latin { TextEncoding::Latin1 } else if v23 { TextEncoding::UTF16 } else { TextEncoding::UTF8 };
    tag.insert(Frame::Text(TextInformationFrame::new(id(name), encoding, value.to_string())));
}

fn set_text(tag: &mut Id3v2Tag, name: &'static str, value: &str, v23: bool) -> bool {
    if says(&values(tag, name), value) {
        return false;
    }
    put_text(tag, name, value, v23);
    true
}

/// `3/12` given a new 3: the count of the whole record is not ours to drop (placed).
fn placed(number: i64, was: &str) -> String {
    match was.find('/') {
        Some(slash) => format!("{number}{}", &was[slash..]),
        None => number.to_string(),
    }
}

/// Which pictures a new cover takes the place of: the front covers, or failing those the ones
/// marked as nothing in particular, which players show as the cover (coversAmong).
fn covers_among(kinds: &[PictureType]) -> Vec<usize> {
    for wanted in [PictureType::CoverFront, PictureType::Other] {
        let found: Vec<usize> = kinds.iter().enumerate().filter(|(_, kind)| **kind == wanted).map(|(at, _)| at).collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

fn front_cover(cover: &Cover) -> Picture {
    Picture::unchecked(cover.data.clone()).pic_type(PictureType::CoverFront).mime_type(cover.mime.clone()).build()
}

fn write_mp3(path: &Path, details: &FileDetails, cover: Option<&Cover>, v23: bool) -> Result<Vec<&'static str>, Refusal> {
    let options = ParseOptions::new().read_properties(false);
    let mut file = MpegFile::read_from(&mut open(path)?, options).map_err(|_| refused("not_mp3"))?;
    if file.id3v2().is_none() {
        file.set_id3v2(Id3v2Tag::new());
    }
    let tag = file.id3v2_mut().ok_or_else(|| refused("not_written"))?;
    let mut changed = Vec::new();
    for (name, frame, value) in [
        ("title", "TIT2", &details.title),
        ("artist", "TPE1", &details.artist),
        ("album", "TALB", &details.album),
        ("albumArtist", "TPE2", &details.album_artist),
    ] {
        if let Some(value) = value {
            if set_text(tag, frame, value, v23) {
                changed.push(name);
            }
        }
    }
    // Through the genre a player reads, which may be a number from ID3v1's list: "(17)" says Rock.
    if let Some(genre) = &details.genre {
        if tag.genre().as_deref() != Some(genre.as_str()) {
            put_text(tag, "TCON", genre, v23);
            changed.push("genre");
        }
    }
    // Only when the year itself differs: a date to the day is not cut to its year for agreeing.
    if let Some(year) = details.year {
        if tag.date().map(|d| i64::from(d.year)) != Some(year) {
            for frame in ["TDRC", "TYER", "TDAT", "TIME"] {
                let _ = tag.remove(&id(frame)).count();
            }
            // A timestamp and not text: lofty writes a v2.3 tag's year as TYER from it, and
            // drops a TDRC that is text, which v2.3 has no frame for.
            let year = u16::try_from(year).map_err(|_| refused("not_written"))?;
            let stamp = Timestamp { year, ..Timestamp::default() };
            tag.insert(Frame::Timestamp(TimestampFrame::new(id("TDRC"), TextEncoding::Latin1, stamp)));
            changed.push("year");
        }
    }
    if let Some(track) = details.track {
        let was = text_of(tag, "TRCK");
        if leading_number(&was) != track {
            put_text(tag, "TRCK", &placed(track, &was), v23);
            changed.push("track");
        }
    }
    if let Some(disc) = details.disc {
        let was = text_of(tag, "TPOS");
        if leading_number(&was) != disc {
            put_text(tag, "TPOS", &placed(disc, &was), v23);
            changed.push("disc");
        }
    }
    if let Some(cover) = cover {
        let pictures: Vec<(PictureType, Vec<u8>)> = (&*tag)
            .into_iter()
            .filter_map(|frame| match frame {
                Frame::Picture(p) => Some((p.picture.pic_type(), p.picture.data().to_vec())),
                _ => None,
            })
            .collect();
        let replaced = covers_among(&pictures.iter().map(|(kind, _)| *kind).collect::<Vec<_>>());
        let same = replaced.len() == 1 && pictures[replaced[0]].0 == PictureType::CoverFront && pictures[replaced[0]].1 == cover.data;
        if !same {
            let kinds: Vec<PictureType> = replaced.iter().map(|at| pictures[*at].0).collect();
            tag.retain(|frame| !matches!(frame, Frame::Picture(p) if kinds.contains(&p.picture.pic_type())));
            tag.insert(Frame::Picture(AttachedPictureFrame::new(TextEncoding::Latin1, front_cover(cover))));
            changed.push("cover");
        }
    }
    if changed.is_empty() {
        return Ok(changed);
    }

    let write_options = WriteOptions::new().use_id3v23(v23);
    let mut out = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|_| refused("copy_not_writable"))?;
    tag.save_to(&mut out, write_options).map_err(|_| refused("not_written"))?;
    // The old tag at the end kept in step where there is one, with what fits in its Latin-1.
    if let Some(old) = file.id3v1().cloned() {
        let mut old: Id3v1Tag = old;
        keep_in_step(&mut old, details, &changed);
        let mut out = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|_| refused("copy_not_writable"))?;
        old.save_to(&mut out, write_options).map_err(|_| refused("not_written"))?;
    }
    Ok(changed)
}

/// Thirty Latin-1 characters a field: only what will go in is put there (keepInStep).
fn keep_in_step(old: &mut Id3v1Tag, details: &FileDetails, changed: &[&str]) {
    let fits = |text: &Option<String>| text.as_ref().filter(|t| t.chars().all(|c| (c as u32) < 0x100)).cloned();
    if changed.contains(&"title") {
        if let Some(text) = fits(&details.title) {
            old.title = Some(text);
        }
    }
    if changed.contains(&"artist") {
        if let Some(text) = fits(&details.artist) {
            old.artist = Some(text);
        }
    }
    if changed.contains(&"album") {
        if let Some(text) = fits(&details.album) {
            old.album = Some(text);
        }
    }
    if changed.contains(&"genre") {
        if let Some(at) = details.genre.as_ref().and_then(|g| GENRES.iter().position(|known| known.eq_ignore_ascii_case(g))) {
            old.genre = Some(at as u8);
        }
    }
    if changed.contains(&"year") {
        old.year = details.year.and_then(|y| u16::try_from(y).ok()).or(old.year);
    }
    if changed.contains(&"track") {
        if let Some(track) = details.track.and_then(|t| u8::try_from(t).ok()) {
            old.track_number = Some(track);
        }
    }
}

// ---- FLAC ----

/// The comments this writes; every other comment in the block is left as found (OWN_FIELDS).
const FLAC_FIELDS: &[&str] = &["TITLE", "ARTIST", "ALBUM", "ALBUMARTIST", "GENRE", "DATE", "TRACKNUMBER", "DISCNUMBER"];

fn set_field(comments: &mut VorbisComments, key: &str, value: &str) -> bool {
    let present: Vec<String> = comments.get_all(key).map(String::from).collect();
    if says(&present, value) {
        return false;
    }
    let _ = comments.remove(key).count();
    comments.push(key.to_string(), value.to_string());
    true
}

fn write_flac(path: &Path, details: &FileDetails, cover: Option<&Cover>) -> Result<Vec<&'static str>, Refusal> {
    let options = ParseOptions::new().read_properties(false);
    let mut file = FlacFile::read_from(&mut open(path)?, options).map_err(|_| refused("not_flac"))?;
    if file.vorbis_comments().is_none() {
        file.set_vorbis_comments(VorbisComments::default());
    }
    let mut changed = Vec::new();
    {
        let comments = file.vorbis_comments_mut().ok_or_else(|| refused("not_written"))?;
        let year = details.year.map(|y| y.to_string());
        let track = details.track.map(|t| t.to_string());
        let disc = details.disc.map(|d| d.to_string());
        for (name, key, value) in [
            ("title", "TITLE", &details.title),
            ("artist", "ARTIST", &details.artist),
            ("album", "ALBUM", &details.album),
            ("albumArtist", "ALBUMARTIST", &details.album_artist),
            ("genre", "GENRE", &details.genre),
        ] {
            if let Some(value) = value {
                if set_field(comments, key, value) {
                    changed.push(name);
                }
            }
        }
        // A date to the day agreeing on its year, a number with its count: already so.
        let first = |comments: &VorbisComments, key: &str| comments.get(key).map(String::from).unwrap_or_default();
        if let Some(year) = &year {
            if leading_number(&first(comments, "DATE").chars().take(4).collect::<String>()).to_string() != *year {
                let _ = comments.remove("DATE").count();
                comments.push("DATE".into(), year.clone());
                changed.push("year");
            }
        }
        for (name, key, value) in [("track", "TRACKNUMBER", &track), ("disc", "DISCNUMBER", &disc)] {
            if let Some(value) = value {
                if leading_number(&first(comments, key)).to_string() != *value {
                    let _ = comments.remove(key).count();
                    comments.push(key.to_string(), value.clone());
                    changed.push(name);
                }
            }
        }
    }
    if let Some(cover) = cover {
        let kinds: Vec<PictureType> = file.pictures().iter().map(|(p, _)| p.pic_type()).collect();
        let replaced = covers_among(&kinds);
        let same = replaced.len() == 1
            && kinds[replaced[0]] == PictureType::CoverFront
            && file.pictures()[replaced[0]].0.data() == cover.data.as_slice();
        if !same {
            for at in replaced.into_iter().rev() {
                file.remove_picture(at);
            }
            let picture = front_cover(cover);
            let information = PictureInformation::from_picture(&picture).unwrap_or_default();
            file.insert_picture(picture, Some(information)).map_err(|_| refused("cover_unreadable"))?;
            changed.push("cover");
        }
    }
    if changed.is_empty() {
        return Ok(changed);
    }
    let mut out = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|_| refused("copy_not_writable"))?;
    file.save_to(&mut out, WriteOptions::new()).map_err(|_| refused("not_written"))?;
    Ok(changed)
}

// ---- holding the copy to what was asked (TagCheck.verify) ----

/// What is wrong with the copy read back, or none: everything asked for says what was asked,
/// everything not asked for what the original said; the pictures those that should be there;
/// nothing of anybody else's lost or added; the old tag still there or not, the ID3 version
/// kept (v2.3 stays v2.3, anything else is v2.4).
fn verify(before: &Report, after: &Report, wanted: &FileDetails, changed: &[&str], cover: Option<&str>) -> Option<String> {
    if after.length_ms != before.length_ms || after.sample_rate != before.sample_rate || after.channels != before.channels {
        return Some(reason("length_changed"));
    }
    let held = |name: &str, asked: Option<String>, was: String, now: String| {
        if changed.contains(&name) { asked.is_some_and(|asked| says(&[now.clone()], &asked) || now == asked) } else { now == was }
    };
    let number = |n: Option<i64>| n.map(|n| n.to_string());
    let fields = [
        ("title", held("title", wanted.title.clone(), before.title.clone(), after.title.clone())),
        ("artist", held("artist", wanted.artist.clone(), before.artist.clone(), after.artist.clone())),
        ("album", held("album", wanted.album.clone(), before.album.clone(), after.album.clone())),
        ("album_artist", held("albumArtist", wanted.album_artist.clone(), before.album_artist.clone(), after.album_artist.clone())),
        ("genre", held("genre", wanted.genre.clone(), before.genre.clone(), after.genre.clone())),
        ("year", held("year", number(wanted.year), before.year.to_string(), after.year.to_string())),
        ("track", held("track", number(wanted.track), before.track.to_string(), after.track.to_string())),
        ("disc", held("disc", number(wanted.disc), before.disc.to_string(), after.disc.to_string())),
    ];
    if let Some((name, _)) = fields.iter().find(|(_, held)| !held) {
        return Some(put(&reason("field_wrong"), &[("1", &reason(&format!("field_{name}")))]));
    }
    let pictures = if changed.contains(&"cover") {
        let Some(cover) = cover else { return Some(reason("cover_unasked")) };
        let front = PictureType::CoverFront.as_u8().to_string();
        let other = PictureType::Other.as_u8().to_string();
        let kind = |line: &String| line.split(':').next().unwrap_or_default().to_string();
        let replaced = if before.pictures.iter().any(|p| kind(p) == front) { &front } else { &other };
        let mut kept: Vec<String> = before.pictures.iter().filter(|p| kind(p) != *replaced).cloned().collect();
        kept.push(cover.to_string());
        kept
    } else {
        before.pictures.clone()
    };
    let (mut now, mut meant) = (after.pictures.clone(), pictures);
    now.sort();
    meant.sort();
    if now != meant {
        return Some(reason("pictures_wrong"));
    }
    if after.others != before.others {
        let lost: Vec<String> = before
            .others
            .iter()
            .filter(|o| !after.others.contains(o))
            .map(|o| o.split(':').next().unwrap_or_default().to_string())
            .collect();
        return Some(if lost.is_empty() { reason("details_added") } else { put(&reason("details_lost"), &[("1", &lost.join(", "))]) });
    }
    if after.id3v1 != before.id3v1 {
        return Some(reason("old_tag_changed"));
    }
    if before.id3v2 != 0 || after.id3v2 != 0 {
        let version = if before.id3v2 == 3 { 3 } else { 4 };
        if after.id3v2 != version {
            return Some(put(&reason("version_wrong"), &[("1", &after.id3v2.to_string()), ("2", &version.to_string())]));
        }
    }
    None
}

// ---- the sound, without lofty (Sound.kt) ----

/// Where the sound is, and for a FLAC the blocks before it that are not the app's to change.
#[derive(Debug, PartialEq)]
struct Layout {
    start: usize,
    end: usize,
    blocks: Vec<(u8, Vec<u8>)>,
}

/// Past every ID3v2 tag at the front: its length four bytes of seven bits each, its header and
/// any footer not counted in it (pastId3v2).
fn past_id3v2(bytes: &[u8]) -> usize {
    let mut at = 0;
    while let Some(header) = bytes.get(at..at + 10) {
        if &header[..3] != b"ID3" || header[6..10].iter().any(|b| *b >= 0x80) {
            break;
        }
        let length = header[6..10].iter().fold(0usize, |sum, b| (sum << 7) | usize::from(*b));
        at += 10 + length + if header[5] & 0x10 != 0 { 10 } else { 0 };
    }
    at
}

/// Short of the old tag at the very end, where there is one (beforeId3v1).
fn before_id3v1(bytes: &[u8]) -> usize {
    let end = bytes.len();
    if end >= 128 && &bytes[end - 128..end - 125] == b"TAG" { end - 128 } else { end }
}

fn mp3(bytes: &[u8]) -> Option<Layout> {
    let (start, end) = (past_id3v2(bytes), before_id3v1(bytes));
    (end > start).then_some(Layout { start, end, blocks: Vec::new() })
}

/// `fLaC`, a run of blocks each saying what it is and how long, then sound to the end: the
/// comments (4), the pictures (6) and the padding (1) may change, every other block must come
/// back as it was.
fn flac(bytes: &[u8]) -> Option<Layout> {
    let mut at = past_id3v2(bytes);
    if bytes.get(at..at + 4)? != b"fLaC" {
        return None;
    }
    at += 4;
    let mut blocks = Vec::new();
    loop {
        let header = bytes.get(at..at + 4)?;
        let kind = header[0] & 0x7f;
        let length = (usize::from(header[1]) << 16) | (usize::from(header[2]) << 8) | usize::from(header[3]);
        at += 4;
        let body = bytes.get(at..at + length)?;
        if ![1, 4, 6].contains(&kind) {
            blocks.push((kind, body.to_vec()));
        }
        at += length;
        if header[0] & 0x80 != 0 {
            break;
        }
    }
    blocks.sort();
    let end = before_id3v1(bytes);
    (end > at).then_some(Layout { start: at, end, blocks })
}

/// What is wrong with the sound in [copy] set against [original], by the reason's name, or none
/// where it is the same sound (Sound.complaint).
fn complaint(kind: Kind, original: &[u8], copy: &[u8]) -> Option<&'static str> {
    let layout = |bytes| if kind == Kind::Flac { flac(bytes) } else { mp3(bytes) };
    let Some(was) = layout(original) else { return Some("sound_original_unknown") };
    let Some(now) = layout(copy) else { return Some("sound_copy_unknown") };
    if now.blocks != was.blocks {
        return Some("sound_described");
    }
    if now.end - now.start != was.end - was.start {
        return Some("sound_length");
    }
    (original[was.start..was.end] != copy[now.start..now.end]).then_some("sound_differs")
}

#[cfg(any(test, feature = "testing"))]
/// A made-up MP3, for tests here and in the window's (writing tags on copies, never a song of
/// anybody's): an ID3v2.3 tag with a title, a comment of somebody else's and a back cover,
/// then MPEG frames of silence, then an ID3v1 tag.
pub fn made_up_mp3(path: &Path) {
    let mut frame = vec![0xff, 0xfb, 0x90, 0x64];
    frame.resize(417, 0);
    let mut sound: Vec<u8> = (0..40).flat_map(|_| frame.clone()).collect();
    let mut old = vec![0u8; 128];
    old[..3].copy_from_slice(b"TAG");
    old[3..9].copy_from_slice(b"Before");
    sound.extend(old);
    std::fs::write(path, &sound).unwrap();
    let mut tag = Id3v2Tag::new();
    tag.insert(Frame::Text(TextInformationFrame::new(id("TIT2"), TextEncoding::Latin1, "Old Title".to_string())));
    tag.insert(Frame::Text(TextInformationFrame::new(id("TRCK"), TextEncoding::Latin1, "2/9".to_string())));
    tag.set_comment("somebody else's note".into());
    let back = Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4, 5, 6]).pic_type(PictureType::CoverBack).mime_type(MimeType::Jpeg).build();
    tag.insert(Frame::Picture(AttachedPictureFrame::new(TextEncoding::Latin1, back)));
    let mut out = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
    tag.save_to(&mut out, WriteOptions::new().use_id3v23(true)).unwrap();
}

/// A file's title, artist and album as its main tag says them, for tests reading back what was
/// written.
#[cfg(any(test, feature = "testing"))]
pub fn read_back(path: &Path) -> [Option<String>; 3] {
    use lofty::file::TaggedFileExt;
    let file = lofty::read_from_path(path).unwrap();
    let tag = file.primary_tag().unwrap();
    [tag.title(), tag.artist(), tag.album()].map(|said| said.map(|s| s.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody else's frames are held to as a set: a tag written again kept them all but put
    /// its TSSE last, and the song's details were refused for "details the original did not
    /// have".
    #[test]
    fn somebody_elses_frames_in_another_order_are_the_same_frames() {
        let frame = |name: &'static str, text: &str| Frame::Text(TextInformationFrame::new(id(name), TextEncoding::Latin1, text.to_string()));
        let (mut first, mut last) = (Id3v2Tag::new(), Id3v2Tag::new());
        first.insert(frame("TSSE", "Lavf58"));
        first.insert(frame("TCOP", "somebody"));
        last.insert(frame("TCOP", "somebody"));
        last.insert(frame("TSSE", "Lavf58"));
        let (mut a, mut b) = (Report::default(), Report::default());
        id3v2_report(&first, &mut a);
        id3v2_report(&last, &mut b);
        assert_eq!(a.others, b.others);
    }

    /// A made-up FLAC: its stream described (44.1 kHz, two channels, a second long), a block of
    /// some application's own, comments, then bytes standing for the sound.
    fn made_up_flac(path: &Path) {
        let mut bytes = b"fLaC".to_vec();
        let mut info = vec![0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0];
        // 44100 Hz, 2 channels, 16 bits, 44100 samples.
        let packed: u64 = (44100u64 << 44) | (1u64 << 41) | (15u64 << 36) | 44100;
        info.extend(packed.to_be_bytes());
        info.extend([0u8; 16]);
        bytes.extend([0x00, 0, 0, info.len() as u8]);
        bytes.extend(&info);
        bytes.extend([0x02, 0, 0, 8]);
        bytes.extend(b"appXdata");
        let vendor = b"made up";
        let mut comments = (vendor.len() as u32).to_le_bytes().to_vec();
        comments.extend(vendor);
        let entries = ["TITLE=Old Title", "COMMENT=somebody else's note"];
        comments.extend((entries.len() as u32).to_le_bytes());
        for entry in entries {
            comments.extend((entry.len() as u32).to_le_bytes());
            comments.extend(entry.as_bytes());
        }
        bytes.extend([0x84, 0, 0, comments.len() as u8]);
        bytes.extend(&comments);
        bytes.extend((0..4000u32).map(|n| (n * 7 % 251) as u8));
        std::fs::write(path, bytes).unwrap();
    }

    fn details() -> FileDetails {
        FileDetails {
            title: Some("Paper Lanterns".into()),
            artist: Some("Nobody Réal".into()),
            album: Some("夜の形".into()),
            album_artist: Some("Nobody Réal".into()),
            genre: Some("Rock".into()),
            year: Some(2019),
            track: Some(3),
            disc: Some(1),
            cover: None,
        }
    }

    fn cover_in(folder: &Path) -> String {
        let path = folder.join("cover.jpg");
        std::fs::write(&path, [0xff, 0xd8, 0xff, 0xe0, 9, 8, 7, 6, 5, 4, 3, 2, 1]).unwrap();
        url::Url::from_file_path(&path).unwrap().to_string()
    }

    #[test]
    fn writes_an_mp3_and_keeps_its_sound_and_its_version() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.mp3");
        made_up_mp3(&path);
        let sound_before = { let b = std::fs::read(&path).unwrap(); let l = mp3(&b).unwrap(); b[l.start..l.end].to_vec() };
        let asked = FileDetails { cover: Some(cover_in(folder.path())), ..details() };
        let result = write(&path, &asked);
        assert_eq!(
            result,
            FileWrite::Written(vec!["title", "artist", "album", "albumArtist", "genre", "year", "track", "disc", "cover"]),
            "{}",
            line_for(&result)
        );
        let after = report(&path, Kind::Mp3).ok().unwrap();
        assert_eq!((after.title.as_str(), after.album.as_str(), after.track, after.year, after.id3v2), ("Paper Lanterns", "夜の形", 3, 2019, 3));
        assert!(after.others.iter().any(|o| o.starts_with("COMM")), "somebody else's comment stays");
        assert_eq!(after.pictures.len(), 2, "the back cover stays beside the new front one");
        let bytes = std::fs::read(&path).unwrap();
        let layout = mp3(&bytes).unwrap();
        assert_eq!(bytes[layout.start..layout.end], sound_before[..], "the sound is the sound it was");
        assert_eq!(&bytes[bytes.len() - 128..bytes.len() - 125], b"TAG");
        assert!(!working_copy(&path).exists());
        // Written again, it already says all of it.
        assert_eq!(write(&path, &asked), FileWrite::Unchanged);
    }

    #[test]
    fn writes_a_flac_and_keeps_what_is_not_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.flac");
        made_up_flac(&path);
        let original = std::fs::read(&path).unwrap();
        let asked = FileDetails { cover: Some(cover_in(folder.path())), ..details() };
        let result = write(&path, &asked);
        assert_eq!(
            result,
            FileWrite::Written(vec!["title", "artist", "album", "albumArtist", "genre", "year", "track", "disc", "cover"]),
            "{}",
            line_for(&result)
        );
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(complaint(Kind::Flac, &original, &bytes), None);
        let after = report(&path, Kind::Flac).ok().unwrap();
        assert_eq!((after.title.as_str(), after.disc), ("Paper Lanterns", 1));
        assert_eq!(after.others, vec!["COMMENT:somebody else's note".to_string()]);
        assert_eq!(write(&path, &asked), FileWrite::Unchanged);
    }

    #[test]
    fn leaves_what_it_cannot_read_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.mp3");
        std::fs::write(&path, b"not a song at all").unwrap();
        assert_eq!(write(&path, &details()), FileWrite::SkippedFormat);
        assert_eq!(std::fs::read(&path).unwrap(), b"not a song at all");
        let missing = FileDetails { cover: Some("file:///nowhere/cover.jpg".into()), ..details() };
        let made = folder.path().join("made.mp3");
        made_up_mp3(&made);
        let before = std::fs::read(&made).unwrap();
        assert!(matches!(write(&made, &missing), FileWrite::Failed(why) if why.contains("cover could not be found")));
        assert_eq!(std::fs::read(&made).unwrap(), before);
    }

    #[test]
    fn a_changed_sound_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.mp3");
        made_up_mp3(&path);
        let original = std::fs::read(&path).unwrap();
        let mut copy = original.clone();
        let layout = mp3(&copy).unwrap();
        copy[layout.start + 100] ^= 1;
        assert_eq!(complaint(Kind::Mp3, &original, &copy), Some("sound_differs"));
        copy.truncate(layout.end - 10);
        assert!(complaint(Kind::Mp3, &original, &copy).is_some());
    }
}


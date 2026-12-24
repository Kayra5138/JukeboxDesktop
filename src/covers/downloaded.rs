//! The sleeve a song downloaded on the phone wears there: the picture its download kept
//! (DownloadStore.artwork), which the phone shows after a cover the app holds and before the
//! file's own picture (getEmbeddedArtworkAsync), for a removed cover too. The phone keeps it with
//! the download's job, in its files, which no backup carries; so the desktop finds the download
//! again from the file itself, which says where it came from (yt-dlp writes the address it was
//! given as the comment), and fetches the same picture the phone's download fetched, once,
//! keeping it as the phone keeps it (`album-artwork`, the SHA-256 of its address).
//!
//! What the phone fetched (DownloadArtwork.resolve and `carried`): for a song, Apple's sleeve
//! where the catalogue confirmed the song (and wrote its record's name into the file), else the
//! video's own picture, the one yt-dlp names first (`maxresdefault`), else `hqdefault`; for a
//! tape, the video's picture alone; for a book from the Internet Archive, the item's picture
//! (books/archive.ts coverOf). A song whose file names no record was not confirmed by Apple
//! (a confirmed one always is on one), so only a song naming one asks Apple again.
//!
//! Without this, songs the phone shows with a cover wore a sleeve here: of 115 in one library, 108
//! were downloads of videos, 7 the parts of one book.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use lofty::prelude::*;
use serde_json::{Value, json};

use super::artwork;
use crate::library::Track;
use crate::places;
use crate::web::Failure;

/// Where a downloaded song's file says it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A YouTube video, by its id.
    Video(String),
    /// An item at the Internet Archive (a LibriVox book), by its identifier.
    Item(String),
    /// A file the phone fetched itself before tagging it (DirectFetch: `…/cache/youtube/<job>/
    /// source/whole.mp3`), which names no item; its book is the one its tape's other parts name.
    Fetched,
}

/// The source the address a downloaded file's comment holds names, if it is one the phone
/// downloads from.
pub fn source_of(address: &str) -> Option<Source> {
    let address = address.trim();
    if let Ok(watch) = crate::youtube::data::input(address)
        && address.contains("://")
        && let Some(id) = watch.strip_prefix("https://www.youtube.com/watch?v=")
    {
        return Some(Source::Video(id.to_string()));
    }
    let url = url::Url::parse(address).ok()?;
    if url.scheme() == "file" {
        let fetched = url.path().contains("/cache/youtube/") && url.path().contains("/source/whole.");
        return fetched.then_some(Source::Fetched);
    }
    let host = url.host_str()?.to_lowercase();
    if !(url.scheme() == "https" || url.scheme() == "http") || !(host == "archive.org" || host.ends_with(".archive.org")) {
        return None;
    }
    // `archive.org/details/<id>`, `archive.org/download/<id>/…` and a machine's own
    // `/<n>/items/<id>/…`, which is where a download is sent.
    let parts: Vec<&str> = url.path_segments()?.filter(|part| !part.is_empty()).collect();
    let id = match parts.as_slice() {
        ["details" | "download", id, ..] => *id,
        [_, "items", id, ..] | ["items", id, ..] => *id,
        _ => return None,
    };
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    valid.then(|| Source::Item(id.to_string()))
}

/// What the file at [path] says it came from: the address yt-dlp was given, which FFmpeg writes
/// as the file's `comment` and again as its `purl`; in an MP3 as two ID3v2 frames of the user's
/// own text (`TXXX`) by those names, which a reading of the usual tags passes over, in an Ogg or a
/// FLAC as Vorbis comments of those names, in an M4A as its comment.
pub fn read_source(path: &Path) -> Option<Source> {
    addresses(path).iter().find_map(|address| source_of(address))
}

/// The addresses a file's tags hold where FFmpeg writes yt-dlp's.
fn addresses(path: &Path) -> Vec<String> {
    use lofty::config::ParseOptions;
    use lofty::file::{AudioFile, FileType};
    use lofty::id3::v2::Frame;
    const NAMES: [&str; 2] = ["comment", "purl"];
    let options = ParseOptions::new().read_properties(false);
    let open = || std::fs::File::open(path).ok();
    let kind = lofty::probe::Probe::open(path).ok().and_then(|probe| probe.guess_file_type().ok()).and_then(|probe| probe.file_type());
    let vorbis = |comments: &lofty::ogg::tag::VorbisComments| -> Vec<String> {
        NAMES.iter().flat_map(|name| comments.get_all(name).map(str::to_string).collect::<Vec<_>>()).collect()
    };
    match kind {
        Some(FileType::Mpeg) => {
            let Some(file) = open().and_then(|mut f| lofty::mpeg::MpegFile::read_from(&mut f, options).ok()) else { return Vec::new() };
            let Some(tag) = file.id3v2() else { return Vec::new() };
            tag.into_iter()
                .filter_map(|frame| match frame {
                    Frame::UserText(text) if NAMES.iter().any(|name| text.description.eq_ignore_ascii_case(name)) => Some(text.content.to_string()),
                    Frame::Comment(comment) => Some(comment.content.to_string()),
                    _ => None,
                })
                .collect()
        }
        Some(FileType::Opus) => open().and_then(|mut f| lofty::ogg::OpusFile::read_from(&mut f, options).ok()).map(|file| vorbis(file.vorbis_comments())).unwrap_or_default(),
        Some(FileType::Vorbis) => open().and_then(|mut f| lofty::ogg::VorbisFile::read_from(&mut f, options).ok()).map(|file| vorbis(file.vorbis_comments())).unwrap_or_default(),
        Some(FileType::Flac) => open()
            .and_then(|mut f| lofty::flac::FlacFile::read_from(&mut f, options).ok())
            .and_then(|file| file.vorbis_comments().map(vorbis))
            .unwrap_or_default(),
        _ => lofty::read_from_path(path)
            .map(|file| file.tags().iter().filter_map(|tag| tag.comment().map(|c| c.to_string())).collect())
            .unwrap_or_default(),
    }
}

/// One song's download, as far as its file and its tape say.
#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub source: Source,
    /// Whether the song is one of a tape's, which took the video's picture alone.
    pub tape: bool,
    /// What the file is tagged as, for Apple to be asked as the phone asked it.
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl Download {
    /// What the record of kept sleeves knows this download by.
    fn key(&self) -> Option<String> {
        match &self.source {
            Source::Video(id) => Some(format!("video:{id}")),
            Source::Item(id) => Some(format!("item:{id}")),
            Source::Fetched => None,
        }
    }

    /// Whether the phone's download asked Apple's catalogue for this song's sleeve and was
    /// answered: a song, not a tape, whose file names the record the catalogue wrote into it.
    pub fn asks_catalogue(&self) -> bool {
        matches!(self.source, Source::Video(_)) && !self.tape && !self.album.trim().is_empty()
    }

    /// The pictures the phone's download took, the first it could have (thumbnails, coverOf).
    pub fn pictures(&self) -> Vec<String> {
        match &self.source {
            // yt-dlp's `thumbnail` for a video it read whole: the best of the pictures it names,
            // `maxresdefault` as WebP; then the phone's own fallback.
            Source::Video(id) => {
                vec![format!("https://i.ytimg.com/vi_webp/{id}/maxresdefault.webp"), format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")]
            }
            Source::Item(id) => vec![format!("https://archive.org/services/img/{}", crate::web::encode(id))],
            Source::Fetched => Vec::new(),
        }
    }
}

/// The downloads of [tracks] (those [skip] does not leave out), read from their files: a part of
/// a book the phone fetched itself takes the item another part of its tape names.
pub fn read_downloads(tracks: &[Track], skip: &dyn Fn(&Track) -> bool, root: &str) -> Vec<(String, Download)> {
    let read: Vec<(&Track, Option<Source>)> =
        tracks.iter().filter(|track| !skip(track)).map(|track| (track, read_source(&track.path))).collect();
    let mut items: HashMap<&str, String> = HashMap::new();
    for (track, source) in &read {
        if let Some(Source::Item(id)) = source {
            items.entry(track.folder.as_str()).or_insert_with(|| id.clone());
        }
    }
    // A part read here names the item for the parts of its tape that were left out of the
    // reading too (those already wearing a cover): looked for among them only where needed.
    let mut wanting_item: Vec<&str> = read
        .iter()
        .filter(|(track, source)| *source == Some(Source::Fetched) && !items.contains_key(track.folder.as_str()))
        .map(|(track, _)| track.folder.as_str())
        .collect();
    wanting_item.dedup();
    for folder in wanting_item {
        let named = tracks.iter().filter(|track| track.folder == folder && skip(track)).find_map(|track| match read_source(&track.path) {
            Some(Source::Item(id)) => Some(id),
            _ => None,
        });
        if let Some(id) = named {
            items.insert(folder, id);
        }
    }
    read.into_iter()
        .filter_map(|(track, source)| {
            let source = match source? {
                Source::Fetched => Source::Item(items.get(track.folder.as_str())?.clone()),
                source => source,
            };
            let download = Download {
                source,
                tape: crate::library::is_tape(&track.folder, root),
                title: track.title.clone(),
                artist: track.artist.clone().unwrap_or_default(),
                album: track.album.clone().unwrap_or_default(),
            };
            Some((track.id.clone(), download))
        })
        .collect()
}

/// The record of the sleeves fetched for downloads, by download (`video:<id>`, `item:<id>`):
/// the name of the picture each kept in `album-artwork` (empty where none could be had), so that
/// Apple is not asked again. Beside the database,
/// the desktop's own: the phone keeps the same with each job (youtube-downloads.json).
fn record_path() -> PathBuf {
    places::data().join("download-covers.json")
}

fn read_record() -> HashMap<String, String> {
    std::fs::read_to_string(record_path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn write_record(record: &HashMap<String, String>) {
    let mut sorted: Vec<(&String, &String)> = record.iter().collect();
    sorted.sort();
    let body: serde_json::Map<String, Value> = sorted.into_iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    if let Err(error) = places::write_whole(&record_path(), &Value::Object(body).to_string()) {
        eprintln!("covers: the downloads' sleeves not written down: {error}");
    }
}

/// The sleeve [download] wears, where it has been fetched: from the record, in [folder].
fn kept(download: &Download, record: &HashMap<String, String>, folder: &Path) -> Option<PathBuf> {
    let name = record.get(&download.key()?).filter(|name| !name.is_empty() && !name.contains(['/', '\\']))?;
    Some(folder.join(name)).filter(|path| std::fs::metadata(path).is_ok_and(|m| m.len() > 0))
}

/// The downloads' sleeves found so far, by song.
static SLEEVES: LazyLock<RwLock<Arc<HashMap<String, PathBuf>>>> = LazyLock::new(RwLock::default);

/// The downloads' sleeves as last settled, by song: what `covers::hold` adds after the covers the
/// app holds and the desktop's own downloads.
pub fn now() -> Arc<HashMap<String, PathBuf>> {
    SLEEVES.read().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Reads which of [tracks] the phone downloaded (those not [held] otherwise) and takes the
/// sleeves already fetched for them; answers those still to be fetched.
pub fn settle(tracks: &[Track], held: &HashMap<String, PathBuf>, root: &str) -> Vec<Download> {
    let mine = now();
    let skip = |track: &Track| held.contains_key(&track.id) && !mine.contains_key(&track.id);
    let downloads = read_downloads(tracks, &skip, root);
    let record = read_record();
    let folder = places::artwork();
    let mut sleeves = HashMap::new();
    let mut wanted: Vec<Download> = Vec::new();
    for (id, download) in downloads {
        match kept(&download, &record, &folder) {
            Some(path) => {
                sleeves.insert(id, path);
            }
            None if !wanted.iter().any(|w| w.key() == download.key()) && !record.contains_key(&download.key().unwrap_or_default()) => {
                wanted.push(download)
            }
            None => {}
        }
    }
    *SLEEVES.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(sleeves);
    wanted
}

/// Whether a pass of fetching is under way, so that a second one asked for meanwhile is not two.
static FETCHING: AtomicBool = AtomicBool::new(false);

/// Fetches the sleeves of [wanted] as the phone's downloads fetched them, one at a time and
/// paced, writing down where each came from: answers how many were kept. A download nothing
/// could be had for is written down as such, and not asked about again; one the network did not
/// answer is left to the next pass.
pub fn fetch(wanted: &[Download], stopped: &dyn Fn() -> bool) -> usize {
    if wanted.is_empty() || FETCHING.swap(true, Ordering::SeqCst) {
        return 0;
    }
    let mut record = read_record();
    let mut kept = 0;
    for download in wanted {
        if stopped() {
            break;
        }
        let Some(key) = download.key() else { continue };
        match fetch_one(download, stopped) {
            Ok(Some(address)) => {
                record.insert(key, address);
                kept += 1;
            }
            Ok(None) => {
                record.insert(key, String::new());
            }
            Err(Failure::Unreachable) => {
                eprintln!("covers: the downloads' sleeves not fetched: no network");
                break;
            }
            Err(_) => {}
        }
        write_record(&record);
    }
    FETCHING.store(false, Ordering::SeqCst);
    kept
}

/// The name of the picture the sleeve of [download] was kept as, None where none could be had.
fn fetch_one(download: &Download, stopped: &dyn Fn() -> bool) -> Result<Option<String>, Failure> {
    if download.asks_catalogue()
        && let Source::Video(id) = &download.source
    {
        let info = json!({"title": download.title, "artist": download.artist});
        let mut meta = crate::youtube::metadata::prepare(&info);
        // Apple's answer, else the video's picture.
        let kept = crate::youtube::catalogue::resolve(&info, &mut meta, id, Some(&download.pictures()[0]), stopped);
        return Ok(kept.as_deref().and_then(name_of));
    }
    let mut last = Failure::Unreadable;
    for picture in download.pictures() {
        if stopped() {
            return Err(Failure::Stopped);
        }
        let got = match download.source {
            Source::Item(_) => crate::youtube::sleeve::archived(&picture),
            _ => artwork::download(&picture),
        };
        match got {
            Ok(path) => return Ok(name_of(&path)),
            Err(Failure::Unreachable) => return Err(Failure::Unreachable),
            Err(failure) => last = failure,
        }
    }
    if last == Failure::Stopped { Err(last) } else { Ok(None) }
}

fn name_of(path: &Path) -> Option<String> {
    path.file_name().and_then(|name| name.to_str()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::TextEncoding;
    use std::borrow::Cow;
    use lofty::id3::v2::{ExtendedTextFrame, Frame, Id3v2Tag};
    use lofty::tag::TagExt;

    const VIDEO: &str = "hBvJyi3fbtA";

    #[test]
    fn a_files_comment_says_where_it_was_downloaded_from() {
        let video = Some(Source::Video(VIDEO.into()));
        assert_eq!(source_of(&format!("https://www.youtube.com/watch?v={VIDEO}")), video);
        assert_eq!(source_of(&format!("https://music.youtube.com/watch?v={VIDEO}&list=PL1")), video);
        assert_eq!(source_of(&format!("https://youtu.be/{VIDEO}")), video);
        let item = Some(Source::Item("art_of_war_librivox".into()));
        assert_eq!(source_of("https://dn721501.ca.archive.org/0/items/art_of_war_librivox/art_of_war_05-06_sun_tzu_64kb.mp3"), item);
        assert_eq!(source_of("https://archive.org/download/art_of_war_librivox/art_of_war_01-02_sun_tzu_64kb.mp3"), item);
        assert_eq!(source_of("https://archive.org/details/art_of_war_librivox"), item);
        assert_eq!(
            source_of("file:///data/user/0/Kayra5138.Jukebox/cache/youtube/3e1d0dce-d82d-42f7-acf3-7cb56bc30e4c/source/whole.mp3"),
            Some(Source::Fetched)
        );
        // Somebody's notes, a search, another site, a file of somebody else's: no download.
        for said in ["somebody else's note", "Lavf61.7.100", "https://example.com/watch?v=hBvJyi3fbtA", "file:///home/someone/a.mp3", "https://archive.org/search?q=x", ""] {
            assert_eq!(source_of(said), None, "{said}");
        }
    }

    /// A made-up MP3 as a phone's download leaves it: MPEG frames of silence and an ID3v2 tag with
    /// a title, an artist and the video's address, as FFmpeg writes it for yt-dlp.
    fn downloaded_mp3(path: &Path, comment: &str) {
        let mut frame = vec![0xff, 0xfb, 0x90, 0x64];
        frame.resize(417, 0);
        let sound: Vec<u8> = (0..40).flat_map(|_| frame.clone()).collect();
        std::fs::write(path, &sound).unwrap();
        let mut tag = Id3v2Tag::new();
        tag.set_title("Boulevard of Broken Dreams".into());
        tag.set_artist("Green Day".into());
        // FFmpeg's own way: the user's text frames, `comment` and `purl`, no COMM frame.
        for name in ["comment", "purl"] {
            tag.insert(Frame::UserText(ExtendedTextFrame::new(TextEncoding::UTF8, Cow::Borrowed(name), Cow::Owned(comment.to_string()))));
        }
        tag.save_to_path(path, WriteOptions::default()).unwrap();
    }

    /// A made-up FLAC with Vorbis comments, as an Opus download carries them (`comment=`).
    fn downloaded_flac(path: &Path, entries: &[&str]) {
        let mut bytes = b"fLaC".to_vec();
        let mut info = vec![0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0];
        let packed: u64 = (44100u64 << 44) | (1u64 << 41) | (15u64 << 36) | 44100;
        info.extend(packed.to_be_bytes());
        info.extend([0u8; 16]);
        bytes.extend([0x00, 0, 0, info.len() as u8]);
        bytes.extend(&info);
        let vendor = b"Lavf61.7.100";
        let mut comments = (vendor.len() as u32).to_le_bytes().to_vec();
        comments.extend(vendor);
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

    #[test]
    fn reads_the_address_out_of_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let mp3 = folder.path().join("song.mp3");
        downloaded_mp3(&mp3, &format!("https://www.youtube.com/watch?v={VIDEO}"));
        assert_eq!(read_source(&mp3), Some(Source::Video(VIDEO.into())));
        let flac = folder.path().join("song.flac");
        downloaded_flac(&flac, &["title=A Beautiful Song", &format!("comment=https://www.youtube.com/watch?v={VIDEO}")]);
        assert_eq!(read_source(&flac), Some(Source::Video(VIDEO.into())));
        let noted = folder.path().join("noted.mp3");
        downloaded_mp3(&noted, "ripped from my own CD");
        assert_eq!(read_source(&noted), None);
        // A comment of the usual kind (COMM), as another program writes one.
        let commented = folder.path().join("commented.mp3");
        downloaded_mp3(&commented, "nothing");
        let mut tag = Id3v2Tag::new();
        tag.set_comment(format!("https://youtu.be/{VIDEO}"));
        tag.save_to_path(&commented, WriteOptions::default()).unwrap();
        assert_eq!(read_source(&commented), Some(Source::Video(VIDEO.into())));
    }

    fn song(id: &str, path: &Path, folder: &str, album: Option<&str>) -> Track {
        Track {
            genre: None,
            id: id.into(),
            path: path.to_path_buf(),
            filename: String::new(),
            folder: folder.into(),
            title: "Part".into(),
            artist: Some("Sun Tzu".into()),
            album: album.map(str::to_string),
            album_artist: None,
            track: None,
            duration_sec: 0.,
            size: 0,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        }
    }

    /// A book in parts, The Art of War: some parts name the Archive's item, the rest only the
    /// phone's own copy of what it fetched; every part wears the item's picture, also where the
    /// part that names it already wears a cover and is not read for one.
    #[test]
    fn a_books_parts_take_the_item_one_of_them_names() {
        let folder = tempfile::tempdir().unwrap();
        let book = "Music/Jukebox/Tapes/The Art of War/";
        let fetched = "file:///data/user/0/Kayra5138.Jukebox/cache/youtube/3e1d0dce/source/whole.mp3";
        let named = "https://dn721501.ca.archive.org/0/items/art_of_war_librivox/art_of_war_05-06_sun_tzu_64kb.mp3";
        let paths: Vec<PathBuf> = (1..=3).map(|n| folder.path().join(format!("{n}.mp3"))).collect();
        downloaded_mp3(&paths[0], fetched);
        downloaded_mp3(&paths[1], named);
        downloaded_mp3(&paths[2], fetched);
        let tracks: Vec<Track> =
            paths.iter().enumerate().map(|(n, path)| song(&format!("desktop:{n}"), path, book, Some("The Art of War"))).collect();
        let item = Source::Item("art_of_war_librivox".into());
        let read = read_downloads(&tracks, &|_| false, "Music/Jukebox");
        assert_eq!(read.len(), 3);
        assert!(read.iter().all(|(_, download)| download.source == item && download.tape && !download.asks_catalogue()));
        let read = read_downloads(&tracks, &|track| track.id == "desktop:1", "Music/Jukebox");
        assert_eq!(read.iter().map(|(id, d)| (id.as_str(), d.source.clone())).collect::<Vec<_>>(), [("desktop:0", item.clone()), ("desktop:2", item)]);
        assert_eq!(read[0].1.pictures(), ["https://archive.org/services/img/art_of_war_librivox"]);
        // A part alone in its tape, naming nothing: no picture to be had for it.
        let alone = read_downloads(&tracks[..1], &|_| false, "Music/Jukebox");
        assert!(alone.is_empty());
    }

    /// Apple was asked and answered only for a song whose file names the record it wrote; a tape
    /// took the video's picture alone; the video's best picture first, then the phone's fallback.
    #[test]
    fn asks_what_the_phones_download_asked() {
        let download = |tape: bool, album: &str| Download {
            source: Source::Video(VIDEO.into()),
            tape,
            title: "Reignbreaker".into(),
            artist: "Djerv".into(),
            album: album.into(),
        };
        assert!(download(false, "Reignbreaker - Single").asks_catalogue());
        assert!(!download(false, "").asks_catalogue());
        assert!(!download(true, "Bir Tat Bir Doku 3 C").asks_catalogue());
        assert_eq!(
            download(false, "").pictures(),
            [format!("https://i.ytimg.com/vi_webp/{VIDEO}/maxresdefault.webp"), format!("https://i.ytimg.com/vi/{VIDEO}/hqdefault.jpg")]
        );
        assert!(download(false, "").pictures().iter().all(|p| artwork::allowed(&url::Url::parse(p).unwrap())));
    }

    #[test]
    fn a_sleeve_is_worn_once_it_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let download = Download { source: Source::Video(VIDEO.into()), tape: false, title: String::new(), artist: String::new(), album: String::new() };
        let mut record = HashMap::new();
        assert_eq!(kept(&download, &record, folder.path()), None);
        record.insert(format!("video:{VIDEO}"), "abc.jpg".to_string());
        assert_eq!(kept(&download, &record, folder.path()), None, "written down, not there");
        std::fs::write(folder.path().join("abc.jpg"), b"\xff\xd8").unwrap();
        assert_eq!(kept(&download, &record, folder.path()), Some(folder.path().join("abc.jpg")));
        record.insert(format!("video:{VIDEO}"), "../abc.jpg".to_string());
        assert_eq!(kept(&download, &record, folder.path()), None, "only a picture of the folder's own");
    }
}

//! What a song is shown as, from its file and the row kept for it, and what an edit of it is
//! saved as (the phone's media/enriched.ts titleShown, artistShown, albumShown,
//! albumArtistShown, and metadata/edit.ts fieldsOf, manualEntry): one rule for the boxes of the
//! details and for every list, held to the phone's answers (data/details.json).

use std::sync::LazyLock;

use regex::Regex;

use super::single::{typed_place, typed_year};
use super::store::Row;
use crate::identify::identify;
use crate::text::{bare_title, fold_for_match, trim_js};

/// What the file says of a song, as far as these rules read it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FileSays {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<i64>,
}

/// Which writing a name found in two is shown in (ScriptNames, `ui:scriptNames`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    Latin,
    Original,
}

static EAST_ASIAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}]").expect("the phone's pattern"));

fn east(text: &str) -> bool {
    EAST_ASIAN.is_match(text)
}

/// A row that says something: not a note that nothing was found.
fn said(found: Option<&Row>) -> Option<&Row> {
    found.filter(|row| !row.not_found())
}

/// [name], or [wanted] where that is the same name in the writing shown and [name] is not in
/// it already (inWriting).
fn in_writing(name: Option<String>, wanted: Option<&str>) -> Option<String> {
    let Some(other) = wanted.map(trim_js).filter(|o| !o.is_empty()) else { return name };
    match name {
        Some(name) if !name.is_empty() => Some(if east(&name) == east(other) { name } else { other.to_string() }),
        _ => Some(other.to_string()),
    }
}

/// Whoever a song is shown as being by (artistShown): the file's word, a lookup's only where
/// the file names nobody, somebody's typed word over both.
pub fn artist_shown(file: &FileSays, found: Option<&Row>, names: Names) -> Option<String> {
    let Some(found) = said(found) else { return file.artist.clone() };
    if found.manual() {
        return found.artist.clone().or_else(|| file.artist.clone());
    }
    let wanted = match names {
        Names::Latin => found.latin_artist.as_deref(),
        Names::Original => found.native_artist.as_deref(),
    };
    in_writing(file.artist.clone().or_else(|| found.artist.clone()), wanted)
}

/// What a song is shown as being called (titleShown): the file's, unless somebody typed
/// another, or a lookup found the song and its name is the file's own without the wrapping, or
/// the same name in the writing shown.
pub fn title_shown(file: &FileSays, found: Option<&Row>, names: Names) -> String {
    let Some(row) = said(found) else { return file.title.clone() };
    if row.manual() {
        return row.title.clone().unwrap_or_else(|| file.title.clone());
    }
    let own = || identify(&file.title, file.artist.as_deref()).title;
    let preferred = match names {
        Names::Latin => row.latin_title.as_deref(),
        Names::Original => row.native_title.as_deref(),
    };
    if let Some(preferred) = preferred.map(trim_js).filter(|p| !p.is_empty()) {
        if east(&own()) != east(preferred) {
            return preferred.to_string();
        }
    }
    if let Some(looked_up) = row.title.as_deref().map(trim_js).filter(|t| !t.is_empty()) {
        let own = fold_for_match(&own());
        if !own.is_empty() && own == fold_for_match(looked_up) {
            return looked_up.to_string();
        }
    }
    bare_title(&file.title, artist_shown(file, found, names).as_deref())
}

/// The record a song is shown on (albumShown): the file's, a lookup's where the file names
/// none, and an edit's typed empty string is no record at all.
pub fn album_shown(file: &FileSays, found: Option<&Row>) -> Option<String> {
    let Some(found) = said(found) else { return file.album.clone() };
    if found.manual() {
        return match &found.album {
            Some(album) => Some(trim_js(album).to_string()).filter(|a| !a.is_empty()),
            None => file.album.clone(),
        };
    }
    file.album.clone().or_else(|| found.album.clone())
}

/// Whether two names are one record (sameRecord).
fn same_record(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => trim_js(left).to_lowercase() == trim_js(right).to_lowercase(),
        _ => false,
    }
}

/// Whoever the record a song is shown on is by (albumArtistShown): the file's word first; a
/// lookup's only to fill a gap, and only for the record it is the artist of.
pub fn album_artist_shown(file: &FileSays, found: Option<&Row>) -> Option<String> {
    let own = file.album_artist.as_deref().map(trim_js).filter(|a| !a.is_empty()).map(String::from);
    let Some(row) = said(found) else { return own };
    if row.manual() {
        return match &row.album_artist {
            Some(said) => Some(trim_js(said).to_string()).filter(|a| !a.is_empty()),
            None => own,
        };
    }
    if own.is_some() {
        return own;
    }
    let said = row.album_artist.as_deref().map(trim_js).filter(|a| !a.is_empty())?;
    let shown = album_shown(file, found);
    (file.album.is_none() || same_record(shown.as_deref(), row.album.as_deref())).then(|| said.to_string())
}

/// The boxes of the details, in their order: title, artist, album artist, album, year, track
/// and disc number (Fields; the phone's FIELDS).
pub type Fields = [String; 7];

pub const YEAR: usize = 4;
pub const TRACK: usize = 5;
pub const DISC: usize = 6;

/// What is known of a song, the file's word where nothing better is (fieldsOf).
pub fn fields_of(file: &FileSays, stored: Option<&Row>) -> Fields {
    let known = said(stored);
    let place = known.and_then(|k| k.track_number).or(file.track_number);
    [
        title_shown(file, stored, Names::Latin),
        artist_shown(file, stored, Names::Latin).unwrap_or_default(),
        album_artist_shown(file, stored).unwrap_or_default(),
        known.and_then(|k| k.album.clone()).or_else(|| file.album.clone()).unwrap_or_default(),
        known.and_then(|k| k.year).filter(|y| *y != 0).map(|y| y.to_string()).unwrap_or_default(),
        place.map(|p| p.to_string()).unwrap_or_default(),
        known.and_then(|k| k.disc_number).map(|d| d.to_string()).unwrap_or_default(),
    ]
}

/// The row an edit is saved as: somebody's, so that no lookup writes over it (manualEntry).
/// [kept] is the row there was, [genre] the song's first tag; the cover is the row's, and a
/// cover taken off by hand stays off. An emptied album or album artist over a file that names
/// one is kept as an empty string: somebody saying there is none.
pub fn manual_entry(track_id: &str, file: &FileSays, kept: Option<&Row>, fields: &Fields, genre: Option<&str>, this_year: i64) -> Row {
    let typed = |at: usize| trim_js(&fields[at]).to_string();
    let named = |text: &Option<String>| text.as_deref().is_some_and(|t| !trim_js(t).is_empty());
    let album = typed(3);
    let album_artist = typed(2);
    Row {
        track_id: track_id.to_string(),
        status: "manual".into(),
        source: Some("manual".into()),
        title: Some(Some(typed(0)).filter(|t| !t.is_empty()).unwrap_or_else(|| file.title.clone())),
        artist: Some(typed(1)).filter(|a| !a.is_empty()),
        album: if !album.is_empty() { Some(album) } else { named(&file.album).then(String::new) },
        album_artist: if !album_artist.is_empty() { Some(album_artist) } else { named(&file.album_artist).then(String::new) },
        genre: genre.map(String::from).or_else(|| kept.and_then(|k| k.genre.clone())),
        year: typed_year(&fields[YEAR], this_year),
        track_number: typed_place(&fields[TRACK]),
        disc_number: typed_place(&fields[DISC]),
        artwork_url: kept.and_then(|k| k.artwork_url.clone()),
        cover_removed_at: kept.and_then(|k| k.cover_removed_at),
        ..Row::default()
    }
}

// ---- several songs at once ----

/// A field that can be set on many songs at once (SHARED_FIELDS), in the order the form shows
/// them. Title, place on the record and disc are each song's own, and the same one typed over a
/// run would be wrong for all but one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SharedField {
    Artist,
    AlbumArtist,
    Album,
    Year,
}

pub const SHARED_FIELDS: [SharedField; 4] = [SharedField::Artist, SharedField::AlbumArtist, SharedField::Album, SharedField::Year];

impl SharedField {
    /// Its box among the details' seven ([Fields]).
    pub fn at(self) -> usize {
        match self {
            SharedField::Artist => 1,
            SharedField::AlbumArtist => 2,
            SharedField::Album => 3,
            SharedField::Year => YEAR,
        }
    }

    /// The phone's name for it.
    pub fn key(self) -> &'static str {
        match self {
            SharedField::Artist => "artist",
            SharedField::AlbumArtist => "albumArtist",
            SharedField::Album => "album",
            SharedField::Year => "year",
        }
    }

    /// What clearing it on a run does to each song (CLEARS): the album artist, the album and the
    /// year are taken away; the artist cannot be (a song is always by somebody), and clearing it
    /// gives each song back the artist its own file names.
    pub fn clears_to_own(self) -> bool {
        self == SharedField::Artist
    }
}

/// What was typed for a run of songs (SharedEdit), by [SHARED_FIELDS]' order. A box left empty
/// is not "make this empty" but "leave each song's own"; emptying a field on all of them is said
/// apart, in [cleared], and a field cleared is cleared whatever was typed in it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SharedEdit {
    pub typed: [String; 4],
    pub cleared: Vec<SharedField>,
}

impl SharedEdit {
    fn clears(&self, field: SharedField) -> bool {
        self.cleared.contains(&field)
    }

    fn typed(&self, field: SharedField) -> &str {
        let at = SHARED_FIELDS.iter().position(|f| *f == field).unwrap_or(0);
        &self.typed[at]
    }

    /// The fields it would set or clear, in the form's order (fieldsSet).
    pub fn fields_set(&self) -> Vec<SharedField> {
        SHARED_FIELDS.into_iter().filter(|&field| self.clears(field) || !trim_js(self.typed(field)).is_empty()).collect()
    }
}

/// What each field says on every song of a run, by [fields_of] (sharedFields): the one thing
/// they all say, trimmed; an empty string where it is empty on all of them; None where they do
/// not all say the same.
pub fn shared_fields(songs: &[(FileSays, Option<Row>)]) -> [Option<String>; 4] {
    let each: Vec<Fields> = songs.iter().map(|(file, row)| fields_of(file, row.as_ref())).collect();
    SHARED_FIELDS.map(|field| {
        let mut values = each.iter().map(|fields| trim_js(&fields[field.at()]).to_string());
        let first = values.next()?;
        values.all(|value| value == first).then_some(first)
    })
}

/// The faint words in a field's box (sharedPlaceholder): what every song says, [empty] where none
/// says anything, and [keep_each] only where they disagree.
pub fn shared_placeholder<'a>(said: Option<&'a str>, keep_each: &'a str, empty: &'a str) -> &'a str {
    match said {
        None => keep_each,
        Some("") => empty,
        Some(said) => said,
    }
}

/// The row one song of a run is saved as, or None where nothing was typed (sharedEditEntry):
/// every field typed goes onto the song, every other is what the song already showed, so that
/// saving makes it the person's without moving anything they did not touch. A cleared field goes
/// in as an emptied box, which [manual_entry] reads as each field has to be read.
pub fn shared_edit_entry(track_id: &str, file: &FileSays, kept: Option<&Row>, edit: &SharedEdit, genre: Option<&str>, this_year: i64) -> Option<Row> {
    let set = edit.fields_set();
    if set.is_empty() {
        return None;
    }
    let mut fields = fields_of(file, kept);
    for field in set {
        fields[field.at()] = if edit.clears(field) { String::new() } else { trim_js(edit.typed(field)).to_string() };
    }
    Some(manual_entry(track_id, file, kept, &fields, genre, this_year))
}

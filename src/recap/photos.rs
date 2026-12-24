//! The artists' photographs on the recap's cards, as the phone has them: found once and kept
//! (media/artistPhotos.ts: what is known this run, then the shared `artist_photos` table, and
//! only then the chain in `details::artist_photo`, the picture kept in `album-artwork` as album
//! covers are), and which card draws which and owes what for it (stats/photos.ts). A row about an
//! artist would rather show the artist than one of their records; where there is no photograph
//! it is the cover it was before, and the card cannot tell which it draws. A card carrying a
//! Commons photograph says whose it is and under which licence at its foot; a card of covers
//! says nothing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use rusqlite::{Connection, OptionalExtension, params};

use super::report::{Body, Card};
use crate::details::artist_photo::Source;
use crate::text::fold_for_match;
use crate::web::Failure;

/// A photograph found for an artist and the words that have to go with it (ArtistPhoto): the
/// licence travels with the file from the lookup to the corner of the card.
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    /// Where the copy on this computer is.
    pub path: PathBuf,
    /// The photographer, none where Commons names nobody.
    pub credit: Option<String>,
    pub licence: String,
}

/// What is known of an artist's photograph (readArtistPhoto): a photograph, `Some(None)` for one
/// looked up who has none, and `None` for one nobody has asked about, which is what keeps a
/// library of artists with no Commons file from costing three requests each on every recap. A
/// photograph whose copy is not on this computer (the folder emptied) is one not asked about yet.
pub fn read(db: &Connection, name: &str) -> Option<Option<Photo>> {
    let row: (Option<String>, Option<String>, Option<String>) = db
        .query_row("SELECT photo_uri, credit, licence FROM artist_photos WHERE artist = ?", [fold_for_match(name)], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .ok()
        .flatten()?;
    let (Some(uri), Some(licence)) = row_parts(&row) else { return Some(None) };
    let path = url::Url::parse(uri).ok().and_then(|url| url.to_file_path().ok()).filter(|path| path.is_file())?;
    Some(Some(Photo { path, credit: row.1.clone(), licence: licence.to_string() }))
}

fn row_parts(row: &(Option<String>, Option<String>, Option<String>)) -> (Option<&str>, Option<&str>) {
    (row.0.as_deref().filter(|uri| !uri.is_empty()), row.2.as_deref().filter(|licence| !licence.is_empty()))
}

/// Writes down what the lookup found, none included (saveArtistPhoto), keyed on the folded name
/// so that an artist is one lookup however the name is spelt; the copy said as an address, as the
/// phone says its own.
pub fn save(db: &Connection, name: &str, photo: Option<&Photo>, now_ms: i64) -> rusqlite::Result<()> {
    let uri = photo.and_then(|photo| url::Url::from_file_path(&photo.path).ok()).map(String::from);
    db.execute(
        "INSERT INTO artist_photos (artist, name, photo_uri, credit, licence, fetched_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(artist) DO UPDATE SET
           name = excluded.name, photo_uri = excluded.photo_uri, credit = excluded.credit,
           licence = excluded.licence, fetched_at = excluded.fetched_at",
        params![fold_for_match(name), name, uri, photo.and_then(|photo| photo.credit.clone()), photo.map(|photo| photo.licence.clone()), now_ms],
    )?;
    Ok(())
}

/// Photographs settled this run, found or not (`found`): the recap asks of the same artists on the
/// chart and again on the last card.
static FOUND: LazyLock<Mutex<HashMap<String, Option<Photo>>>> = LazyLock::new(Mutex::default);

/// How a photograph is looked for: the chain, and the copy kept of the picture it names.
pub struct Finding<'a> {
    pub lookup: &'a dyn Fn(&str) -> Result<Option<Source>, Failure>,
    pub keep: &'a dyn Fn(&str) -> Result<PathBuf, Failure>,
    pub now_ms: i64,
}

/// The photograph of [name], found once and kept (artistPhotoFor), or none, which is the common
/// answer: the card falls back to the cover. A request that never arrived is not written down:
/// offline is no answer about the artist, and keeping it as one would cost somebody who opened
/// their recap on a train every photograph in it for good. A refusal of what was asked (a 4xx
/// but a timeout or a throttle) is kept: asked again it would be refused again.
pub fn photo_for(db: &Connection, name: &str, finding: Option<&Finding>) -> Option<Photo> {
    let key = fold_for_match(name);
    if key.is_empty() {
        return None;
    }
    if let Some(known) = FOUND.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return known.clone();
    }
    if let Some(stored) = read(db, name) {
        FOUND.lock().unwrap_or_else(|p| p.into_inner()).insert(key, stored.clone());
        return stored;
    }
    // Nothing more where only what is kept may be read (a picture of the app taken without asking).
    let finding = finding?;
    let remember = |photo: Option<Photo>| {
        FOUND.lock().unwrap_or_else(|p| p.into_inner()).insert(key.clone(), photo.clone());
        let _ = save(db, name, photo.as_ref(), finding.now_ms);
        photo
    };
    let refused = |failure: &Failure| matches!(failure, Failure::Refused(status) if (400..500).contains(status) && *status != 408 && *status != 429);
    match (finding.lookup)(name) {
        Ok(None) => remember(None),
        Ok(Some(source)) => match (finding.keep)(&source.url) {
            Ok(path) => remember(Some(Photo { path, credit: source.credit, licence: source.licence })),
            Err(failure) if refused(&failure) => remember(None),
            Err(_) => None,
        },
        Err(failure) if refused(&failure) => remember(None),
        Err(_) => None,
    }
}

/// Forgets what this run found, for a test that reads the table afresh.
#[cfg(any(test, feature = "testing"))]
pub fn forget_found() {
    FOUND.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

/// The artists [cards] draw by a photograph where there is one, in the order the cards come
/// (the viewer's `named`): the chart's, whoever the last card ends on, the new face listened to
/// longest, the artists in the picture of the kind of listener.
pub fn named(cards: &[Card]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for card in cards {
        for name in drawn_on(card) {
            if !out.iter().any(|known| known == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// The artists [card] draws by a photograph where there is one (photoFor: only a row about
/// people; a song or a genre has none, and asked by its key would find whoever shares its name).
pub fn drawn_on(card: &Card) -> Vec<&str> {
    match &card.body {
        Body::Ranking { of: "artists", entries, .. } => entries.iter().map(|entry| entry.key.as_str()).collect(),
        Body::Closing { artist: Some(artist), .. } => vec![artist.as_str()],
        Body::NewFaces { faces, .. } => faces.stuck.iter().map(|stuck| stuck.name.as_str()).collect(),
        Body::Listener { listener, .. } => listener.pictures.iter().filter_map(|picture| picture.name.as_deref()).collect(),
        _ => Vec::new(),
    }
}

/// Licences that owe no credit (OWES_NOTHING): a photograph given to everyone is not named.
fn owes_nothing(licence: &str) -> bool {
    let licence = licence.trim().to_lowercase();
    // `pd\b`: a word of its own, as JavaScript's word boundary reads one.
    licence.starts_with("public domain") || licence.starts_with("cc0") || (licence.starts_with("pd") && !licence[2..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

/// A Commons account's name as it is credited, without the `User:` it is filed under (nameOf).
fn name_of(credit: &str) -> String {
    let bare = match credit.get(..5) {
        Some(user) if user.eq_ignore_ascii_case("user:") => &credit[5..],
        _ => credit,
    };
    bare.trim().to_string()
}

/// The credit one photograph owes where it is shown on its own (the player column's Artist tab),
/// as a card's is said: none for one given to everyone.
pub fn credit_of(photo: &Photo, words: &super::words::Words) -> Option<String> {
    if owes_nothing(&photo.licence) {
        return None;
    }
    let name = photo.credit.as_deref().map(name_of).filter(|name| !name.is_empty());
    Some(words.photos(1, name.as_deref(), &photo.licence.split_whitespace().collect::<Vec<_>>().join("\u{a0}")))
}

/// The credit [card] owes its photographs, one short line, or none (creditsOn): who took them and
/// under which licences, said once (`Photos: Jane Doe, Ali Veli · CC BY-SA 3.0, CC BY 4.0`); a
/// photograph given to everyone left out, a photographer Commons does not name leaving only the
/// licence. Driven by the card, since the duty follows what is on the picture that is posted.
pub fn credits_on(card: &Card, photos: &HashMap<String, Photo>, words: &super::words::Words) -> Option<String> {
    let shown: Vec<&Photo> = drawn_on(card).into_iter().filter_map(|name| photos.get(name)).collect();
    let owed: Vec<&Photo> = shown.into_iter().filter(|photo| !owes_nothing(&photo.licence)).collect();
    if owed.is_empty() {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    for name in owed.iter().filter_map(|photo| photo.credit.as_deref()).map(name_of).filter(|name| !name.is_empty()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // Each licence kept whole on a line: broken after `CC` it reads as two things.
    let mut licences: Vec<String> = Vec::new();
    for licence in owed.iter().map(|photo| photo.licence.split_whitespace().collect::<Vec<_>>().join("\u{a0}")) {
        if !licences.contains(&licence) {
            licences.push(licence);
        }
    }
    Some(words.photos(owed.len() as i64, (!names.is_empty()).then(|| names.join(", ")).as_deref(), &licences.join(", ")))
}

//! A photograph of an artist, as the phone finds one for the recap's cards (metadata/
//! artistPhoto.ts): MusicBrainz does not keep pictures, but it records which Wikimedia Commons
//! file is the artist's, and Commons keeps the licence and the photographer's name beside the
//! file. Only that chain ends with everything a card that is then posted has to say about the
//! picture, which is why it was chosen over the easier sources. Three requests, each of which may
//! end the chain quietly: most artists of a personal library have no Commons file at all.

use serde_json::Value;

use super::musicbrainz::{MusicBrainz, escape_lucene};
use crate::text::fold_for_match;
use crate::web::{Failure, encode};

/// How wide a copy Commons is asked for (THUMBNAIL_WIDTH): its originals are a camera's whole
/// pictures, and the largest a card draws a photograph written out is 132 units, 396 pixels.
pub const THUMBNAIL_WIDTH: u32 = 640;

/// How close to the best hit an artist has to be to be believed (MIN_ARTIST_SCORE).
const MIN_ARTIST_SCORE: f64 = 90.;

/// Where to fetch the picture, and its terms (ArtistPhotoSource).
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// A copy Commons made at the width asked for, not the original.
    pub url: String,
    /// Who took it as Commons has them; none where the file does not say.
    pub credit: Option<String>,
    /// The licence's short name, `CC BY-SA 4.0`.
    pub licence: String,
}

/// The artist the search is sure of, if it is sure of one (confidentArtistId): only the first
/// hit, over the bar, and called what was asked for; the best of a search for a name nobody has
/// is still scored a hundred, and was somebody else's face.
pub fn confident_artist_id(search: &Value, wanted: Option<&str>) -> Option<String> {
    let best = search["artists"].as_array()?.first()?;
    // A hit with no score is not under the bar, as `undefined < 90` is not.
    if best["score"].as_f64().is_some_and(|score| score < MIN_ARTIST_SCORE) {
        return None;
    }
    if let Some(wanted) = wanted
        && fold_for_match(best["name"].as_str().unwrap_or("")) != fold_for_match(wanted)
    {
        return None;
    }
    best["id"].as_str().map(str::to_string)
}

/// [text] with its per-cent escapes undone; as it is where one does not make sense, as the
/// phone's decodeURIComponent throws on (decodedOr).
fn decoded_or(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let byte = text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok());
            let Some(byte) = byte else { return text.to_string() };
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The Commons file an artist's relations name, as the file's own name (commonsFileOf): only a
/// file page on commons.wikimedia.org, which carries a licence; an `image` that points at a band's
/// site or an article is no picture.
pub fn commons_file_of(artist: &Value) -> Option<String> {
    static FILE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^https?://commons\.wikimedia\.org/wiki/File:([^?#]+)").expect("the phone's pattern"));
    for relation in artist["relations"].as_array().into_iter().flatten() {
        if relation["type"].as_str() != Some("image") {
            continue;
        }
        if let Some(found) = FILE.captures(relation["url"]["resource"].as_str().unwrap_or(""))
            && !found[1].is_empty()
        {
            return Some(decoded_or(&found[1]).replace('_', " "));
        }
    }
    None
}

/// Where Commons is asked about one file, the copy's address and the licence in one answer
/// (commonsQuery), its query written as the phone writes it.
pub fn commons_query(file: &str) -> String {
    let width = THUMBNAIL_WIDTH.to_string();
    let parameters = [
        ("action", "query"),
        ("titles", &format!("File:{file}")),
        ("prop", "imageinfo"),
        ("iiprop", "url|extmetadata"),
        ("iiurlwidth", &width),
        ("format", "json"),
    ];
    let query: Vec<String> = parameters.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect();
    format!("https://commons.wikimedia.org/w/api.php?{}", query.join("&"))
}

/// The plain words out of a scrap of HTML (stripMarkup): Commons keeps the photographer as a link
/// to their page, often in templates; the tags taken out, the few entities left read, the spaces
/// made one.
pub fn strip_markup(html: &str) -> String {
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"<[^>]*>").expect("a pattern"));
    static ENTITY: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"&(#\d+|#x[0-9a-fA-F]+|\w+);").expect("a pattern"));
    static SPACES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\s+").expect("a pattern"));
    let untagged = TAG.replace_all(html, " ");
    let read = ENTITY.replace_all(&untagged, |found: &regex::Captures| {
        let name = &found[1];
        if let Some(number) = name.strip_prefix('#') {
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse::<u32>().ok(),
            };
            return code.filter(|code| *code > 0).and_then(char::from_u32).map_or_else(|| found[0].to_string(), String::from);
        }
        match name.to_lowercase().as_str() {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => " ",
            _ => return found[0].to_string(),
        }
        .to_string()
    });
    SPACES.replace_all(&read, " ").trim().to_string()
}

/// The picture and its terms out of what Commons answered (photoFrom): refused where the file has
/// no licence, however good its picture, since what is on a card is posted and a licence cannot
/// be guessed at.
pub fn photo_from(answer: &Value) -> Option<Source> {
    let pages = answer["query"]["pages"].as_object()?;
    let info = pages.values().find_map(|page| page["imageinfo"].as_array().and_then(|infos| infos.first()))?;
    let url = info["thumburl"].as_str().or(info["url"].as_str())?;
    let licence = strip_markup(info["extmetadata"]["LicenseShortName"]["value"].as_str().unwrap_or(""));
    if url.is_empty() || licence.is_empty() {
        return None;
    }
    let credit = strip_markup(info["extmetadata"]["Artist"]["value"].as_str().unwrap_or(""));
    Some(Source { url: url.to_string(), credit: (!credit.is_empty()).then_some(credit), licence })
}

/// A photograph of [name], or none (lookupArtistPhoto): MusicBrainz searched by the plain name,
/// not the fielded `artist:` form (which splits `Şebnem Ferah` and finds nobody), what its query
/// language reads as its own taken out; its relations; then Commons, asked by [commons]. A failure
/// is said as it came, since "no picture" is worth keeping for good and "nobody answered" is worth
/// asking again.
pub fn lookup(name: &str, brainz: &MusicBrainz, commons: &dyn Fn(&str) -> Result<Value, Failure>) -> Result<Option<Source>, Failure> {
    let wanted = crate::text::trim_js(name);
    if wanted.is_empty() {
        return Ok(None);
    }
    let search = brainz.get(&format!("/artist/?query={}&fmt=json&limit=1", encode(&escape_lucene(wanted))))?;
    let Some(id) = confident_artist_id(&search, Some(wanted)) else { return Ok(None) };
    let artist = brainz.get(&format!("/artist/{id}?inc=url-rels&fmt=json"))?;
    let Some(file) = commons_file_of(&artist) else { return Ok(None) };
    Ok(photo_from(&commons(&commons_query(&file))?))
}

/// [lookup] over the network: MusicBrainz at the pace the app keeps for it whoever asks, and
/// Commons asked once.
pub fn look_up(name: &str) -> Result<Option<Source>, Failure> {
    let mut found = Ok(None);
    super::catalogues_until(&|| false, |brainz, _| found = lookup(name, brainz, &crate::web::get_json));
    found
}

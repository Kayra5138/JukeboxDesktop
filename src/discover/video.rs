//! Which video is the song (the phone's discover/video.ts): what is typed into YouTube for a song
//! known only by its name, and which of what came back is that song. Videos are as the Search
//! tab keeps them (`src/youtube`): JSON, the phone's `YouTubeVideo`.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::copies::version_words_of;
use crate::credit::without_brackets;
use crate::text::{Candidate, VARIANT_MARKERS, fold_for_match, match_score, tokens, trim_js};

/// What is typed into YouTube for a song known only by its name. The one wording, whoever asks
/// (findQuery).
pub fn find_query(artist: &str, title: &str) -> String {
    trim_js(&format!("{artist} {title} official audio")).to_string()
}

/// How close in seconds a video has to be to the recording to be taken for it on its length
/// alone (SAME_LENGTH_SEC).
const SAME_LENGTH_SEC: f64 = 2.;

static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Script=Latin}").expect("Latin"));
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}").expect("a letter"));
/// What is said about the upload, any case (JavaScript's `i` without `u` folds ASCII alone).
static UPLOAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u:official|audio|video|music|lyrics?|topic|mv|pv|hd|4k)").expect("upload words"));
static TOPIC_OR_OFFICIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u:topic|official)").expect("a channel's word"));

/// Whether a video's title is in another writing than the song's, so that not finding the song's
/// words in it says nothing: `いってらっしゃい` for `Itterasshai` (inOtherWriting). The artist's
/// name and what is said about the upload are left out first, and the letters that remain are
/// counted, Latin against the rest. This is the only ground on which a video whose name does not
/// say it is the song may be taken for it: a title in the same writing without the song's words
/// is the name of another song, as `bôa – Twilight` was downloaded and filed as `Frozen`.
pub fn in_other_writing(song_title: &str, video_title: &str, artist: &str) -> bool {
    let latin = |text: &str| LATIN.find_iter(text).count();
    let letters = |text: &str| LETTER.find_iter(text).count();
    let mut rest = video_title.to_string();
    if !trim_js(artist).is_empty() {
        rest = rest.replace(artist, " ");
    }
    let rest = UPLOAD.replace_all(&rest, " ");
    let song_latin = latin(song_title) * 2 > letters(song_title);
    let rest_letters = letters(&rest);
    if rest_letters == 0 {
        return false;
    }
    let rest_latin = latin(&rest) * 2 > rest_letters;
    song_latin != rest_latin
}

/// A song as [choose_video] is asked for it: its name, its artist, its length where known, and
/// whether whoever asks takes the likeliest video where none can be shown to be it (Discover).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub duration_sec: Option<f64>,
    pub loose: bool,
}

fn title_of(video: &Value) -> &str {
    video.get("title").and_then(Value::as_str).unwrap_or("")
}

fn channel_of(video: &Value) -> &str {
    video.get("channel").and_then(Value::as_str).unwrap_or("")
}

fn duration_of(video: &Value) -> Option<f64> {
    video.get("duration").and_then(Value::as_f64)
}

/// The video that is this song, out of what a search for it came back with (chooseVideo).
///
/// Never a cover, a live take or a reaction where the studio recording was asked for, never a
/// whole concert, never one whose length says it is something else, and never one whose title,
/// readable, names another song ([in_other_writing]). Among what is left it is tried four ways,
/// the surest first: by its name, every word of the title in the video's and the two near enough
/// as a whole; by its length, on the artist's own channel or a video that names the artist, a
/// recording being as long as it is to the second wherever it is put. The other two are for
/// whoever said `loose`, which is Discover, offering a song it has just been told exists: by its
/// length alone, the first that fits to the second; and the first that is not ruled out, within
/// the wide margin where the length is known and naming the artist where it is not. Results are
/// taken in YouTube's order, its own opinion of which is meant.
pub fn choose_video<'a>(song: &Wanted, videos: &'a [Value]) -> Option<&'a Value> {
    let query = format!("{} {}", song.artist, song.title);
    let folded_query = fold_for_match(&query);
    let wanted: Vec<&str> = folded_query.split(' ').collect();
    let variant = |word: &str| VARIANT_MARKERS.contains(&word) || ["cover", "acoustic", "reaction", "tutorial"].contains(&word);
    // The words of the song's own name, not of what a catalogue added in brackets after it.
    let title_words = tokens(&without_brackets(song.title));
    let length = song.duration_sec.filter(|seconds| *seconds > 0.);
    let artist = fold_for_match(song.artist);

    // What the song's brackets say about which recording it is, which its name is compared
    // without: a video of `Let Me Heal You` is not `Let Me Heal You (demo)`. Each such word has
    // to be in the video's title too.
    let version = version_words_of(song.title);

    let possible: Vec<&Value> = videos
        .iter()
        .filter(|video| {
            let Some(duration) = duration_of(video).filter(|d| *d != 0. && !d.is_nan() && *d <= 1200.) else { return false };
            let folded = fold_for_match(title_of(video));
            let said: Vec<&str> = folded.split(' ').collect();
            if !version.iter().all(|word| said.contains(&word.as_str())) {
                return false;
            }
            if said.iter().any(|word| variant(word) && !wanted.contains(word)) {
                return false;
            }
            length.is_none_or(|length| (duration - length).abs() <= 15_f64.max(length * 0.15))
        })
        .collect();

    let mut named: Vec<(f64, &Value)> = possible
        .iter()
        .map(|&video| {
            let words = tokens(title_of(video));
            let title_matches = if title_words.is_empty() {
                fold_for_match(title_of(video)).contains(&fold_for_match(song.title))
            } else {
                title_words.iter().all(|word| words.contains(word))
            };
            if !title_matches {
                return (0., video);
            }
            // With the recording's own words from the brackets: a demo asked for is not marked
            // down for saying it is one.
            let asked = format!("{} {} {}", song.artist, without_brackets(song.title), version.join(" "));
            let candidate = Candidate { title: title_of(video), artist: Some(channel_of(video)), album: None };
            let score = match_score(trim_js(&asked), &candidate);
            let lifted = if TOPIC_OR_OFFICIAL.is_match(channel_of(video)) { 0.1 } else { 0. };
            (if score >= 0.8 { score + lifted } else { 0. }, video)
        })
        .filter(|(score, _)| *score > 0.)
        .collect();
    named.sort_by(|a, b| super::js::by_difference(b.0 - a.0));
    if let Some(&(_, video)) = named.first() {
        return Some(video);
    }

    let same_length =
        |video: &Value| length.is_some_and(|length| (duration_of(video).unwrap_or(0.) - length).abs() <= SAME_LENGTH_SEC);
    let names = |video: &Value| {
        !artist.is_empty() && (fold_for_match(channel_of(video)).contains(&artist) || fold_for_match(title_of(video)).contains(&artist))
    };
    // Past here the name has not said it is the song, which it is only allowed to fail to say in
    // another writing.
    let unreadable = |video: &Value| in_other_writing(song.title, title_of(video), song.artist);
    if let Some(video) = possible.iter().copied().find(|video| same_length(video) && names(video) && unreadable(video)) {
        return Some(video);
    }
    if !song.loose {
        return None;
    }
    let readable: Vec<&Value> = possible.into_iter().filter(|video| unreadable(video)).collect();
    readable
        .iter()
        .find(|video| same_length(video))
        .or_else(|| readable.iter().find(|video| length.is_some() || names(video)))
        .copied()
}

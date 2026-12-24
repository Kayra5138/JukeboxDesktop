//! Telling a song from another recording of it, for a list of songs to go and find (the phone's
//! discover/variants.ts).
//!
//! A catalogue built from what people played holds every form a song was ever played in: the
//! album cut, the same cut remastered, the concert, the karaoke track off the single's B-side,
//! the ninety seconds an anime opened with. Two things go wrong if they are all taken as songs.
//! Somebody who has `Numb` is offered `Numb (2011 Remaster)`, which is the thing they have; and
//! somebody who has never heard the band is offered `Numb (Live in Texas)`, which is not where
//! anybody would choose to start.
//!
//! So there are two readings here. A note that only says how a recording was issued is taken
//! off, and what is left is the song and is compared as the song. A note that says the
//! recording is a different one makes it a different one, and it is not suggested.

use std::sync::LazyLock;

use regex::Regex;

pub use crate::credit::lead_artist;
use crate::text::{VARIANT_MARKERS, fold_for_match, trim_js};
// Its home is the text helpers, where the recap uses it too; still to be had from here.
pub use crate::text::plain_title;

/// Words that make a recording another take wherever in the title they stand (ANYWHERE).
/// Nobody calls a song `Karaoke`; half of them are written without a bracket round them:
/// `Xtreme Vibes off vocal`.
const ANYWHERE: &[&str] = &["instrumental", "karaoke", "nightcore", "remix", "remixed", "acapella"];

/// Words that only mean it in a note: inside a bracket, or after a dash (IN_A_NOTE). `Live and
/// Let Die` is a song and `Let Die (Live)` is a concert. The app's own list of such words is the
/// start of it, and the rest are the ones a catalogue of listens is full of.
const NOTE_WORDS: &[&str] = &[
    "acoustic", "cover", "unplugged", "session", "sessions", "rehearsal", "bootleg", "concert", "mix", "dub", "medley",
    "commentary", "interview", "skit", "slowed", "reverb", "inst", "rework", "reworked", "reconstruction", "alternate",
    "outtake", "interlude", "intro", "outro",
];

fn in_a_note(word: &str) -> bool {
    VARIANT_MARKERS.contains(&word) || NOTE_WORDS.contains(&word)
}

/// `version` and `edition`, which say another take unless everything said with them is only how
/// the same take was issued (ISSUE_WORDS, PLAIN_ISSUE). `Numb (Album Version)` is the song;
/// `Running with the Wolves (WolfWalkers Version)` is something made out of it. One exception by
/// name: a `(Taylor's Version)` is the recording its artist means people to hear.
const ISSUE_WORDS: &[&str] = &["version", "edition", "ver"];
const PLAIN_ISSUE: &[&str] = &[
    "album", "single", "original", "studio", "explicit", "clean", "mono", "stereo", "deluxe", "bonus", "track", "remaster",
    "remastered", "the", "lp", "ep", "full", "standard", "taylor", "s",
];

fn issued_otherwise(words: &[&str]) -> bool {
    words.iter().any(|word| ISSUE_WORDS.contains(word))
        && !words.iter().all(|word| {
            ISSUE_WORDS.contains(word)
                || PLAIN_ISSUE.contains(word)
                || (!word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// The same said in two words, or in Japanese, where a word is not something a space ends
/// (phrases). Folded here the way a title is folded before it is searched, and not written out
/// folded: folding takes the voicing marks off kana along with every other accent.
fn phrases(list: &[&str]) -> Regex {
    let alternatives: Vec<String> = list.iter().map(|phrase| fold_for_match(phrase).replace(' ', " ?")).collect();
    Regex::new(&alternatives.join("|")).expect("the phone's phrases")
}

static PHRASES: LazyLock<Regex> = LazyLock::new(|| {
    phrases(&[
        "sped up", "speed up", "off vocal", "tv size", "tv edit", "anime size", "game size", "short ver", "a cappella",
        "vocal only", "カラオケ", "オフボーカル",
    ])
});
/// Believed only in a note, for what the folding costs: with its mark gone `ライブ`, a concert,
/// is `ライフ`, a life, and there are songs called that (NOTE_PHRASES).
static NOTE_PHRASES: LazyLock<Regex> = LazyLock::new(|| phrases(&["インスト", "ライブ", "tv サイズ", "アニメ サイズ", "ゲーム サイズ"]));

/// Titles that are the whole of what a track is and none of a song's name (WHOLE_TITLE).
const WHOLE_TITLE: &[&str] = &["intro", "outro", "interlude", "skit", "prelude", "untitled"];

/// A day written out, which in a title is the night of a concert: `(2003-07-03 Belfort)`
/// (A_DATE; JavaScript's `\b` and `\d` without the `u` flag are ASCII's).
static A_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)(19|20)[0-9]{2}\s?[-‐‑./]\s?[0-9]{1,2}\s?[-‐‑./]\s?[0-9]{1,2}(?-u:\b)").expect("a date")
});

/// Where a title stops being the song's name and starts being a note about it (NOTE_STARTS).
/// The phone's `\s-(?=\S)` looks ahead; only where the match starts is wanted, which is the same
/// with the letter after taken in.
static NOTE_STARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[（【「『〜~]|\s[-–—]\s|\s-\S").expect("a note's start"));
static NOTE_PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[()\[\]（）【】]|\s[-–—]\s").expect("a note's parts"));

/// What kind of other take a title says it is, or None for the song itself (anotherTake). The
/// word is returned and not only the fact, so that whoever asked can say why something was left
/// out, and so that a test can.
pub fn another_take(title: &str) -> Option<String> {
    let whole = fold_for_match(title);
    // A track called nothing but what it is for: the forty seconds before the first song.
    if WHOLE_TITLE.contains(&whole.as_str()) {
        return Some(whole);
    }
    if let Some(phrase) = PHRASES.find(&whole) {
        return Some(phrase.as_str().to_string());
    }
    if let Some(word) = whole.split(' ').find(|word| ANYWHERE.contains(word)) {
        return Some(word.to_string());
    }

    // A title that begins with a bracket is a name in brackets, not a note.
    let at = NOTE_STARTS.find(title).map(|found| found.start()).filter(|&at| at > 0)?;
    let note = &title[at..];
    if A_DATE.is_match(note) {
        return Some("live".into());
    }
    let folded = fold_for_match(note);
    if let Some(said) = NOTE_PHRASES.find(&folded) {
        return Some(said.as_str().to_string());
    }
    if let Some(word) = folded.split(' ').find(|word| in_a_note(word)) {
        return Some(word.to_string());
    }
    // Each bracket on its own: `(feat. X) (Album Version)` is one plain note and one name.
    for part in NOTE_PARTS.split(note) {
        let folded = fold_for_match(part);
        let words: Vec<&str> = folded.split(' ').filter(|word| !word.is_empty()).collect();
        if issued_otherwise(&words) {
            return Some("version".into());
        }
    }
    None
}

/// Records that are, as a whole, another take of what is on them (A_CONCERT,
/// A_COLLECTION_OF_TAKES).
static A_CONCERT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^| )(live (at|in|from|on) |in concert|unplugged|mtv unplugged)|( live)$").expect("a concert")
});
static A_COLLECTION_OF_TAKES: LazyLock<Regex> =
    LazyLock::new(|| phrases(&["remixes", "remixed", "instrumentals", "karaoke", "カラオケ", "off vocal"]));

/// Whether the record a recording is on says what its title does not (recordOfTakes): `Only You`
/// on `Roseland NYC Live`. Read more warily than a title, because a record can be called
/// anything: `Live Through This` is a studio album, so `live` counts where it ends the name or is
/// followed by where.
pub fn record_of_takes(release: Option<&str>) -> bool {
    let Some(release) = release.filter(|release| !release.is_empty()) else { return false };
    let name = fold_for_match(release);
    A_CONCERT.is_match(&name) || A_COLLECTION_OF_TAKES.is_match(&name)
}

/// A record named for the night it was taped: `2022-06-10: Primavera Sound Festival` (DATED).
static DATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(19|20)[0-9]{2}\s?[-‐‑./]\s?[0-9]{1,2}\s?[-‐‑./]\s?[0-9]{1,2}(?-u:\b)").expect("a dated record")
});
static LEFTOVERS: LazyLock<Regex> = LazyLock::new(|| {
    let words = phrases(&[
        "demo", "demos", "unreleased", "outtakes", "rarities", "bootleg", "like a version", "cast recording", "b sides",
        "b side", "sessions", "session", "radio broadcast", "broadcast", "interview", "interviews", "commentary", "tribute",
    ]);
    Regex::new(&format!("(^| )({})( |$)", words.as_str())).expect("leftovers")
});

/// What is wrong with the record a recording is on, as a word, or None (doubtfulRecord). For
/// recordings from a catalogue of everything anybody played, where the title is clean and the
/// record is the giveaway: `Cruel Summer` off `2022-06-10: Primavera Sound Festival`, `Oooh Baby`
/// off `Demo & Unreleased`, and a song with no record at all, which is somebody's upload under a
/// famous name. Not asked of a record a shop sells: there the shop has already said what the
/// track is, in the track's own bracket.
pub fn doubtful_record(release: Option<&str>) -> Option<String> {
    let Some(release) = release.filter(|release| !trim_js(release).is_empty()) else {
        return Some("no record".into());
    };
    if DATED.is_match(release) {
        return Some("dated".into());
    }
    if record_of_takes(Some(release)) {
        return Some("takes".into());
    }
    LEFTOVERS.captures(&fold_for_match(release)).map(|said| said[2].to_string())
}

/// Genres that say a recording is not music: somebody talking (TALK).
const TALK: &[&str] = &["interview", "spoken word", "audiobook", "comedy", "stand-up", "speech", "audio drama", "radio play"];

pub fn is_talk(tags: &[String]) -> bool {
    tags.iter().any(|tag| TALK.contains(&tag.to_lowercase().as_str()))
}

static NOBODY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[\[<]").expect("nobody"));

/// Names the catalogue files a recording under when it does not know who made it: `[unknown]`,
/// `<information not found>` (isNobody). None is somebody whose songs can be gone and found.
pub fn is_nobody(artist: &str) -> bool {
    NOBODY.is_match(artist)
}

/// One key for every spelling of one song by one artist (looseSongKey): the first name of the
/// credit, because the guests are what two catalogues disagree about, and the title read the way
/// the rest of an album is matched against the library, a bracket dropped unless it says the take
/// is another one. So `Numb`, `Numb [2011 Remaster]` and `Numb (feat. Jay-Z)` are one key and
/// `Numb (Live)` is its own: somebody who has only the concert recording may be offered the song,
/// and the concert recording they have is never offered to them again.
pub fn loose_song_key(title: &str, artist: Option<&str>) -> String {
    let artist = artist.unwrap_or("");
    let plain = plain_title(title, (!artist.is_empty()).then_some(artist));
    format!("{}|{}", fold_for_match(&lead_artist(artist)), crate::lookup::rest::loose_title(&plain))
}

static FEATURING_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s(feat|ft|featuring)\s.*$").expect("a guest"));
static NOTE_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(\s([0-9]{4}\s)?(remaster|remastered|version|mono|stereo|official|audio|video|lyric|lyrics|hd|hq|explicit|clean)(\s[0-9]{4})?)+$",
    )
    .expect("an issue's words")
});

/// The nearest thing to [loose_song_key] that can be made from a key folded already
/// (loosenFolded). The songs to keep away from arrive as `artist|title` folds, with the brackets
/// gone; what can still be seen is a trailing `feat …` and a trailing run of the words that only
/// describe an issue. It errs toward leaving a key alone.
pub fn loosen_folded(key: &str) -> String {
    let Some(bar) = key.find('|') else { return key.to_string() };
    let title = &key[bar + 1..];
    let loose = FEATURING_TAIL.replace(title, "");
    let loose = NOTE_TAIL.replace(&loose, "");
    let loose = trim_js(&loose);
    format!("{}|{}", &key[..bar], if loose.is_empty() { title } else { loose })
}

static GUESTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s(feat|ft|featuring|with|and|vs|x)\s.*$").expect("the guests"));

/// A folded `artist|title` key with the artist cut down to the first name of the credit, as near
/// as a fold lets that be told (leadOfFolded): `Halsey` in one catalogue and `Halsey feat. SUGA`
/// in the other are one song. Only ever compared with a key cut the same way, so a band with
/// `and` in its name is cut on both sides alike.
pub fn lead_of_folded(key: &str) -> String {
    let Some(bar) = key.find('|') else { return key.to_string() };
    let loose = loosen_folded(key);
    let credit = &key[..bar];
    let cut = GUESTS.replace(credit, "");
    let cut = trim_js(&cut);
    let artist = if cut.is_empty() { credit } else { cut };
    let title = &loose[loose.find('|').map_or(0, |at| at + 1)..];
    format!("{artist}|{title}")
}

/// How long a song can be and still be one (isSongLength): under a minute and a quarter it is
/// an intro or a jingle, over ten minutes a medley or a whole side of a record. Nobody saying is
/// given the benefit of the doubt.
pub fn is_song_length(seconds: Option<f64>) -> bool {
    seconds.is_none_or(|seconds| (75. ..=600.).contains(&seconds))
}

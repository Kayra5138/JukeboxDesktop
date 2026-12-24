//! Why a song is on the list, as something that can be said (the phone's discover/why.ts).
//!
//! A recommendation that cannot explain itself is a stranger's guess. The build knows a good deal
//! about each song: which of somebody's artists led to it and how near it is to them, what it is
//! tagged, whether its artist is new to the library. That is kept with the song as data and not
//! as a sentence, so that the sentence is made in whatever language the app is in when it is
//! read and not the one it was in when the list was built.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::js;

/// How the song was come by (Why.kind): `yours` is by an artist somebody plays, `near` by a
/// neighbour of one or two of them, `tags` found by what it is tagged and by nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhyKind {
    Yours,
    Near,
    Tags,
}

/// Who said its artist is near the first of the seeds: the people who play both, the shop that
/// files them together, or both (Why.witness).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Witness {
    Listenbrainz,
    Deezer,
    Both,
}

/// What is known of why a song is on the list (Why).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Why {
    pub kind: WhyKind,
    /// The artists somebody plays that led here, the one that counted most first. A second is
    /// only named where it pulled at least six tenths as hard as the first: "because you play X
    /// and Y" is a claim about both. For `yours`, that artist and nobody else.
    pub seeds: Vec<String>,
    /// The tags that were asked about, where it was found by tags.
    pub searched: Vec<String>,
    /// The song's own genres, the nearest to the song first.
    pub tags: Vec<String>,
    /// How near its artist is to the nearest of those seeds, from nought to one; null where
    /// unknown.
    #[serde(serialize_with = "js::write_maybe_number")]
    pub similarity: Option<f64>,
    /// Its artist is not in the library and has never been played.
    pub fresh: bool,
    /// Absent on a song gathered before this was kept, and on one by an artist somebody plays,
    /// where nobody had to say anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness: Option<Witness>,
    /// For a song by an artist somebody has but was not started from: the artists that were, and
    /// that led to it (`seeds` is then the artist themself: "More from Pomme").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The lines said here, the phone's `t.discover.why` and `t.discover.panel` (data/words, under
/// `discover`), and whether they are French, which joins « de » to a name by the name (`de`).
#[derive(Deserialize, Clone, Debug)]
pub struct WhyWords {
    pub why: Lines,
    pub panel: Panel,
    #[serde(skip)]
    pub french: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Lines {
    pub more_from: String,
    pub because_you_play: String,
    pub both: String,
    pub like: String,
    pub with_genre: String,
    pub from_tags: String,
    pub unexplained: String,
    pub very_near: String,
    pub near: String,
    pub farther: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Panel {
    pub familiar: String,
    pub fresh: String,
}

/// The lines in the language in use.
pub fn words() -> WhyWords {
    words_in(crate::words::now())
}

/// The lines in the language at [place] among the app's.
pub fn words_in(place: usize) -> WhyWords {
    let mut words = (*crate::words::part_in::<WhyWords>(place, "discover")).clone();
    words.french = crate::words::languages().get(place).is_some_and(|language| language.id == "fr");
    words
}

static LES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^les\s").expect("les"));
static LE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^le\s").expect("le"));
static VOWEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[aeiouàâäéèêëîïôöùûüœæ]").expect("a vowel"));

/// « de » before a name, as French joins it (the phone's fr/grammar.ts `de`): « de Pomme »,
/// « d’Adele », « des Rita Mitsouko », « du Grand Orchestre ». An h is left alone, since whether
/// it elides depends on the name and « de » before one is never wrong enough to stumble over.
/// The French lines come out of the phone's strings with the name's slot after a plain « de »
/// (`Plus de {artist}`), as `de` writes it before a slot's brace; the name is joined here.
pub fn de(name: &str) -> String {
    let after = |letters: usize| name.chars().skip(letters).collect::<String>();
    if LES.is_match(name) {
        return format!("des {}", after(4));
    }
    if LE.is_match(name) {
        return format!("du {}", after(3));
    }
    if VOWEL.is_match(name) { format!("d’{name}") } else { format!("de {name}") }
}

/// [line] said of [artist]: in French, with « de » joined to the name.
fn of_artist(line: &str, artist: &str, words: &WhyWords) -> String {
    if words.french && line.contains("de {artist}") {
        return fill(&line.replacen("de {artist}", "{artist}", 1), &[("artist", &de(artist))]);
    }
    fill(line, &[("artist", artist)])
}

/// [said] with each `{slot}` filled at once, as the phone's line is made from its arguments: a
/// name that happens to hold a `{slot}` of its own is not filled again.
fn fill(said: &str, slots: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(said.len());
    let mut rest = said;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}').and_then(|close| slots.iter().find(|(slot, _)| *slot == &after[..close]).map(|(_, value)| (close, value))) {
            Some((close, value)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The line under a song (explain), in the language in use: by an artist somebody plays, "More
/// from X", with a genre where there is one; by a neighbour of two or more of them, "Because you
/// play X and Y"; by a neighbour of one, "Like X · dream pop", the genre the song's own, which is
/// what tells two neighbours of the same artist apart; found by its tags, "From the dream pop +
/// shoegaze you play". At most two names: a third does not fit a row and says no more.
#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub fn explain(why: &Why) -> String {
    explain_in(why, &words())
}

/// [explain] in the words given.
pub fn explain_in(why: &Why, words: &WhyWords) -> String {
    let said = &words.why;
    let genre = why.tags.first().filter(|genre| !genre.is_empty());
    let tagged = |line: String| match genre {
        Some(genre) => fill(&said.with_genre, &[("line", &line), ("genre", genre)]),
        None => line,
    };
    if why.kind == WhyKind::Tags || why.seeds.is_empty() {
        let about: &[String] = if why.searched.is_empty() { &why.tags[..why.tags.len().min(2)] } else { &why.searched };
        return if about.is_empty() { said.unexplained.clone() } else { fill(&said.from_tags, &[("tags", &about.join(" + "))]) };
    }
    if why.kind == WhyKind::Yours {
        return tagged(of_artist(&said.more_from, &why.seeds[0], words));
    }
    if why.seeds.len() >= 2 {
        let both = fill(&said.both, &[("first", &why.seeds[0]), ("second", &why.seeds[1])]);
        return fill(&said.because_you_play, &[("artists", &both)]);
    }
    tagged(of_artist(&said.like, &why.seeds[0], words))
}

/// The same for a song as it is kept, including one kept before any of this (explainEntry): a
/// list saved by an earlier version has songs with a `because` line and no `why`, said the way
/// they always were.
#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub fn explain_entry(why: Option<&Why>, because: &str, familiar: bool) -> String {
    explain_entry_in(why, because, familiar, &words())
}

pub fn explain_entry_in(why: Option<&Why>, because: &str, familiar: bool, words: &WhyWords) -> String {
    match why {
        Some(why) => explain_in(why, words),
        None => fill(if familiar { &words.panel.familiar } else { &words.panel.fresh }, &[("because", because)]),
    }
}

/// How near, as a word and not a number: nobody is helped by "0.62 similar" (nearnessWord).
pub fn nearness_word(similarity: Option<f64>) -> Option<String> {
    nearness_word_in(similarity, &words())
}

pub fn nearness_word_in(similarity: Option<f64>, words: &WhyWords) -> Option<String> {
    let similarity = similarity?;
    let said = &words.why;
    Some(if similarity >= 0.6 {
        said.very_near.clone()
    } else if similarity >= 0.25 {
        said.near.clone()
    } else {
        said.farther.clone()
    })
}

//! What somebody has said about the artists Discover showed them, and what follows from it (the
//! phone's discover/taste.ts).
//!
//! The listening history says what is liked. This is the other half: what was done with a
//! suggestion. A song kept, a song sent away, a song skipped ten seconds in, a song heard to the
//! end: each says something about the song, which was always acted on, and something about
//! whoever made it, which was not. Sending away three songs by one band and being shown a fourth
//! is the list not listening.
//!
//! Nothing here reads the database, the clock or the network. It is given rows and a time and
//! answers with numbers, so every rule in it has a test.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::js;
use super::variants::lead_artist;
use crate::text::fold_for_match;

pub use super::chance::chance;

const DAY: i64 = 86_400_000;

/// What happened to one artist's song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Kept,
    Excluded,
    Skipped,
    Finished,
    Blocked,
}

/// One thing that happened to one artist's song (Feedback). `at` is when, where that is known;
/// a song kept or sent away before the table kept dates has none, and one without is taken to
/// be old: it says nothing about the artist any more. Taken for recent, as it used to be, three
/// songs sent away at any time in the app's life left their artist out for good.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    pub kind: Kind,
    /// The credit as it was written; the first name in it is who this is about.
    pub artist: String,
    #[serde(default)]
    pub at: Option<i64>,
}

/// How an artist stands, from everything said about their songs (Standing).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    pub name: String,
    pub kept: u32,
    pub excluded: u32,
    pub skipped: u32,
    pub finished: u32,
    /// What the artist's score is multiplied by. One is "nothing said either way".
    pub factor: f64,
    /// Not to be suggested at all for now: sent away too often, or blocked.
    pub out: bool,
    /// Blocked by name, which nothing but unblocking undoes.
    pub blocked: bool,
}

/// How long a keep or an exclusion goes on counting: half a year, long enough that "for a long
/// while" is true of an artist sent away, short enough that a band somebody could not stand in
/// the spring gets one more chance by the winter (FEEDBACK_DAYS).
pub const FEEDBACK_DAYS: i64 = 180;
/// How long a skip or a finished play counts. A skip is a mood as often as a verdict.
pub const LISTENING_DAYS: i64 = 30;
/// Each song of theirs sent away, and the artist counts for this much of what it did.
pub const EXCLUDED_FACTOR: f64 = 0.6;
/// Each song of theirs kept, and it counts for this much more, up to [MOST_KEEPS].
pub const KEPT_FACTOR: f64 = 1.3;
const MOST_KEEPS: f64 = 3.;
/// This many more songs sent away than kept, and the artist is left out: one is a song and two
/// is a coincidence; a keep takes one back (OUT_AFTER).
pub const OUT_AFTER: i64 = 3;
/// An early skip, set against what was heard through; see [standings].
pub const SKIPPED_FACTOR: f64 = 0.85;
pub const FINISHED_FACTOR: f64 = 1.1;
const MOST_SKIPS: f64 = 4.;
const MOST_FINISHES: f64 = 4.;

/// The name an artist is known by here: the first of the credit, folded (artistKey).
pub fn artist_key(credit: &str) -> String {
    fold_for_match(&lead_artist(credit))
}

/// Every artist anything was said about, and where that leaves them (standings), by
/// [artist_key]. For one artist: each song sent away in the last half year multiplies by 0.6;
/// each song kept by 1.3, up to three of them; three more sent away than kept and the artist is
/// out, until enough of those are six months old, a song sent away at a time nobody wrote down
/// taken to be older than that; listening in the last month is netted, an early skip one against
/// and a play heard to the end half of one for, what is left multiplying by 0.85 a skip (four at
/// most) or 1.1 a play (four at most), so that an artist somebody has never played, skipped twice
/// in the first seconds, counts for 0.72; and a block is a block. Only the first name of a credit
/// is held to any of it: a guest on a song somebody could not stand did not make the song.
pub fn standings(feedback: &[Feedback], now: i64) -> HashMap<String, Standing> {
    let mut all: HashMap<String, Standing> = HashMap::new();
    for event in feedback {
        let key = artist_key(&event.artist);
        if key.is_empty() {
            continue;
        }
        let within = if matches!(event.kind, Kind::Skipped | Kind::Finished) { LISTENING_DAYS } else { FEEDBACK_DAYS };
        // A block is a block whenever it was made. Anything else counts for its time, and with no
        // date its time is over.
        if event.kind != Kind::Blocked && event.at.is_none_or(|at| at > now || at < now - within * DAY) {
            continue;
        }
        let standing = all.entry(key).or_insert_with(|| Standing {
            name: lead_artist(&event.artist),
            kept: 0,
            excluded: 0,
            skipped: 0,
            finished: 0,
            factor: 1.,
            out: false,
            blocked: false,
        });
        match event.kind {
            Kind::Blocked => standing.blocked = true,
            Kind::Kept => standing.kept += 1,
            Kind::Excluded => standing.excluded += 1,
            Kind::Skipped => standing.skipped += 1,
            Kind::Finished => standing.finished += 1,
        }
    }
    for standing in all.values_mut() {
        let against = f64::from(standing.skipped) - f64::from(standing.finished) / 2.;
        let listening = if against > 0. {
            SKIPPED_FACTOR.powf(MOST_SKIPS.min(against))
        } else {
            FINISHED_FACTOR.powf(MOST_FINISHES.min(-against))
        };
        standing.factor = EXCLUDED_FACTOR.powf(f64::from(standing.excluded))
            * KEPT_FACTOR.powf(MOST_KEEPS.min(f64::from(standing.kept)))
            * listening;
        standing.out = standing.blocked || i64::from(standing.excluded) - i64::from(standing.kept) >= OUT_AFTER;
    }
    all
}

/// How much an artist counts for, and whether at all (standingOf's answer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Counted {
    pub factor: f64,
    pub out: bool,
}

/// How much an artist counts for, and whether at all, by any name they go under (standingOf):
/// each name's factor multiplied in once.
pub fn standing_of(all: &HashMap<String, Standing>, credits: &[Option<&str>]) -> Counted {
    let mut counted = Counted { factor: 1., out: false };
    let mut seen: Vec<String> = Vec::new();
    for credit in credits {
        let key = artist_key(credit.unwrap_or(""));
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        if let Some(standing) = all.get(&key) {
            counted.factor *= standing.factor;
            counted.out |= standing.out;
        }
        seen.push(key);
    }
    counted
}

/* Where what was said is kept. */

/// A row of `discover_exclusions`, as far as this reads one (ExclusionRow). `created_at` is not
/// a column yet; read if it ever is, so that what was said can grow old.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExclusionRow {
    pub id: String,
    pub song_key: String,
    pub title: String,
    pub artist: String,
    pub reason: String,
    pub until_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
}

/// The three things done to that table from here, so that a test can be the table
/// (ExclusionStore).
pub trait ExclusionStore {
    fn all(&self) -> Vec<ExclusionRow>;
    fn put(&mut self, row: ExclusionRow);
    fn remove(&mut self, id: &str);
}

/// The reason an artist's row carries (ARTIST_REASON). A song's row is `blocked`, `saved`,
/// `expired` or `unmatched`; an artist's is this, in the same table, and nothing that lists
/// excluded songs lists it, and allowing a song again cannot remove it.
pub const ARTIST_REASON: &str = "artist";

/// What an artist's row is filed under, by name and by catalogue id (artistBlockKey,
/// artistBlockId). Both are in the set of things to keep away from that a selection is handed,
/// which is how a block reaches the choosing of songs with nothing new passed to it.
pub fn artist_block_key(credit: &str) -> String {
    format!("artist:{}", artist_key(credit))
}

pub fn artist_block_id(mbid: &str) -> String {
    format!("artist-mbid:{mbid}")
}

/// Never this artist again, until [unblock_artist_in] (blockArtistIn). The row is filed by the
/// catalogue's id where there is one: a name is spelled three ways and an id is not.
pub fn block_artist_in(store: &mut dyn ExclusionStore, credit: &str, mbid: Option<&str>) {
    let name = lead_artist(credit);
    if artist_key(&name).is_empty() {
        return;
    }
    store.put(ExclusionRow {
        id: artist_block_key(&name),
        song_key: match mbid.filter(|mbid| !mbid.is_empty()) {
            Some(mbid) => artist_block_id(mbid),
            None => artist_block_key(&name),
        },
        title: String::new(),
        artist: name,
        reason: ARTIST_REASON.into(),
        until_at: None,
        created_at: None,
    });
}

/// By the name, or by the row's own id as [blocked_artists_in] gave it (unblockArtistIn).
pub fn unblock_artist_in(store: &mut dyn ExclusionStore, name_or_id: &str) {
    let wanted = if name_or_id.starts_with("artist:") { name_or_id.to_string() } else { artist_block_key(name_or_id) };
    for row in store.all() {
        if row.reason == ARTIST_REASON && row.id == wanted {
            store.remove(&row.id);
        }
    }
}

/// An artist blocked, as Settings lists them (BlockedArtist).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockedArtist {
    pub id: String,
    pub artist: String,
    pub mbid: Option<String>,
}

pub fn blocked_artists_in(store: &dyn ExclusionStore) -> Vec<BlockedArtist> {
    let mut blocked: Vec<BlockedArtist> = store
        .all()
        .into_iter()
        .filter(|row| row.reason == ARTIST_REASON)
        .map(|row| BlockedArtist {
            mbid: row.song_key.strip_prefix("artist-mbid:").map(str::to_string),
            id: row.id,
            artist: row.artist,
        })
        .collect();
    blocked.sort_by(|left, right| js::order(&fold_for_match(&left.artist), &fold_for_match(&right.artist)));
    blocked
}

/// What the table says, as things that happened (feedbackFrom): a song saved is a keep, a song
/// blocked is an exclusion and an artist's row is a block. A song that only ran out its time on
/// the list, or could not be found, says nothing about anybody.
pub fn feedback_from(rows: &[ExclusionRow]) -> Vec<Feedback> {
    rows.iter()
        .filter_map(|row| {
            let kind = match row.reason.as_str() {
                "saved" => Kind::Kept,
                "blocked" => Kind::Excluded,
                ARTIST_REASON => Kind::Blocked,
                _ => return None,
            };
            (!row.artist.is_empty()).then(|| Feedback { kind, artist: row.artist.clone(), at: row.created_at })
        })
        .collect()
}

/// An early skip, by the rule the listening profile already goes by (isEarlySkip): under thirty
/// seconds and under a quarter of the song, a song of no known length taken for two minutes.
pub fn is_early_skip(seconds_played: f64, duration_sec: Option<f64>) -> bool {
    let length = duration_sec.filter(|d| *d != 0. && !d.is_nan()).unwrap_or(120.);
    seconds_played < js::min(30., length * 0.25)
}

/* Whose neighbours to go and look at. */

/// Why an artist is being started from (SeedSource).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SeedSource {
    Recent,
    Kept,
    AllTime,
    Library,
}

/// An artist a list is built out from (Seed). `titles` are songs somebody has under this name,
/// the most played first: what says which artist of the name is meant, put on by whoever knows
/// the library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seed {
    pub name: String,
    /// How hard it pulls, from nought to one.
    pub weight: f64,
    pub source: SeedSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titles: Option<Vec<String>>,
}

/// An artist and how much of something: the listening profile's score, seconds ever played,
/// tracks in the library ([by_artist]'s answer too).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Amount {
    pub name: String,
    pub amount: f64,
}

/// What [choose_seeds] goes by (SeedInput).
pub struct SeedInput<'a> {
    /// Artists by what was played lately, as the listening profile scores them.
    pub recent: &'a [Amount],
    /// Artists a Discover song was kept from.
    pub kept: &'a [String],
    /// Artists by everything ever played, in seconds.
    pub all_time: &'a [Amount],
    /// Artists by how many of their tracks are in the library.
    pub library: &'a [Amount],
    pub standings: &'a HashMap<String, Standing>,
    pub limit: usize,
    pub edition: &'a str,
}

/// What each rung is worth beside the one above it.
const KEPT_WEIGHT: f64 = 0.7;
const ALL_TIME_WEIGHT: f64 = 0.6;
const LIBRARY_WEIGHT: f64 = 0.4;

/// The artists a list is built out from (chooseSeeds), down a ladder and only as far down it as
/// is needed: what was played in the last month, each by the square root of its share of the
/// most played and by what was said about it; artists a Discover song was kept from, at 0.7, so
/// that keeping a song makes that artist's neighbours likelier at once; where that is not twice
/// as many as are wanted, everything ever played, at 0.6; and where that is still short, the
/// library itself by how many tracks of each artist it holds, at 0.4. Of those, the strongest
/// half are always started from and the other places are drawn from the next few by weight, with
/// [chance]: anchored on what is played most, the rest moving about between refreshes. An artist
/// that is out is not started from: somebody who has sent the artist away three times has said
/// something about that crowd.
pub fn choose_seeds(input: &SeedInput) -> Vec<Seed> {
    let all = input.standings;
    let limit = input.limit;
    // In the order they were wanted, as the phone's Map keeps them.
    let mut wanted: Vec<(String, Seed)> = Vec::new();
    let add = |wanted: &mut Vec<(String, Seed)>, name: &str, weight: f64, source: SeedSource| {
        let key = artist_key(name);
        if key.is_empty() || wanted.iter().any(|(known, _)| *known == key) || !(weight > 0.) {
            return;
        }
        let standing = all.get(&key);
        if standing.is_some_and(|standing| standing.out) {
            return;
        }
        // What was said about them moves them up or down the order, within reason.
        let said = 1.25_f64.min(0.25_f64.max(standing.map_or(1., |standing| standing.factor)));
        wanted.push((key, Seed { name: name.to_string(), weight: weight * said, source, titles: None }));
    };
    let rung = |wanted: &mut Vec<(String, Seed)>, rows: &[Amount], scale: f64, source: SeedSource| {
        let top = js::max_from_zero(rows.iter().map(|row| row.amount));
        if top <= 0. {
            return;
        }
        let mut sorted: Vec<&Amount> = rows.iter().collect();
        sorted.sort_by(|left, right| js::by_difference(right.amount - left.amount));
        for row in sorted {
            add(wanted, &row.name, scale * (js::max(0., row.amount) / top).sqrt(), source);
        }
    };

    rung(&mut wanted, input.recent, 1., SeedSource::Recent);
    for name in input.kept {
        add(&mut wanted, name, KEPT_WEIGHT, SeedSource::Kept);
    }
    if wanted.len() < limit * 2 {
        rung(&mut wanted, input.all_time, ALL_TIME_WEIGHT, SeedSource::AllTime);
    }
    if wanted.len() < limit * 2 {
        rung(&mut wanted, input.library, LIBRARY_WEIGHT, SeedSource::Library);
    }

    // Brought back under one together, and not each cut off at one: cut off singly, the
    // favourite could gain nothing from having been heard to the end while everybody below it
    // gained a quarter. Divided by the heaviest, the favourite is one and the rest are the shares
    // they really are.
    let heaviest = js::max_from_zero(wanted.iter().map(|(_, seed)| seed.weight));
    if heaviest > 1. {
        for (_, seed) in &mut wanted {
            seed.weight /= heaviest;
        }
    }

    // A stable order before anything is drawn: by weight, and by name where two weigh the same.
    let mut ordered: Vec<Seed> = wanted.into_iter().map(|(_, seed)| seed).collect();
    ordered.sort_by(|left, right| {
        js::by_difference(right.weight - left.weight).then_with(|| js::order(&artist_key(&left.name), &artist_key(&right.name)))
    });
    let anchors = limit.div_ceil(2).min(ordered.len());
    let open = limit - anchors;
    let mut drawn: Vec<(f64, Seed)> = ordered[anchors..ordered.len().min(anchors + open * 3)]
        .iter()
        // The larger the weight, the nearer the root is to one: a heavier artist is likelier to
        // be drawn and a lighter one is never impossible.
        .map(|seed| (chance(input.edition, &artist_key(&seed.name)).powf(1. / seed.weight), seed.clone()))
        .collect();
    drawn.sort_by(|left, right| js::by_difference(right.0 - left.0));
    drawn.truncate(open);

    let mut chosen: Vec<Seed> = ordered.into_iter().take(anchors).chain(drawn.into_iter().map(|(_, seed)| seed)).collect();
    chosen.sort_by(|left, right| js::by_difference(right.weight - left.weight));
    chosen
}

/// Seconds of listening by credit, as seconds by artist (byArtist): a credit of three names is
/// three artists who each made a third of it. The spelling kept is the first one met.
pub fn by_artist<T>(
    rows: &[T],
    credit: impl Fn(&T) -> Option<&str>,
    amount: impl Fn(&T) -> f64,
    split: impl Fn(Option<&str>) -> Vec<String>,
) -> Vec<Amount> {
    let mut totals: Vec<Amount> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let names = split(credit(row));
        for name in &names {
            let key = fold_for_match(name);
            if key.is_empty() {
                continue;
            }
            let share = amount(row) / names.len() as f64;
            match at.get(&key) {
                Some(&index) => totals[index].amount += share,
                None => {
                    at.insert(key, totals.len());
                    totals.push(Amount { name: name.clone(), amount: share });
                }
            }
        }
    }
    totals
}

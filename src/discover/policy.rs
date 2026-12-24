//! What Discover is told to do and how it chooses (the phone's discover/policy.ts): its settings
//! as somebody chose them, the key a song is known by, the tags somebody listens to and what
//! fits them, the month's listening as a profile, what a song that could not be found is called,
//! and which songs make up a list.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::chance::{chance, edition_text};
use super::js;
use super::nearness::share_places;
use super::song::Song;
use super::taste::{artist_block_id, artist_block_key};
use super::variants::{lead_artist, lead_of_folded, loosen_folded};
use crate::credit::split_credit;
use crate::text::{fold_for_match, trim_js};

pub const DAY: i64 = 86_400_000;

/// What somebody has chosen about Discover (DiscoverSettings). `ready` is how many of the next
/// songs are kept fetched ahead of being asked for, and `wifi_only` is about those songs and no
/// others: one somebody taps is fetched over whatever connection there is. `preview` is kept only
/// where it says no (a tapped song that is not ready is heard as a thirty-second preview while it
/// is fetched, unless somebody said not to). Other parts of Discover keep choices of their own in
/// the same place (`popularity`), so a field this does not know is carried through as it was
/// found, in `others`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverSettings {
    #[serde(flatten)]
    pub others: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<bool>,
    pub count: u32,
    pub refresh_days: u32,
    pub ready: u32,
    pub wifi_only: bool,
}

impl<'de> Deserialize<'de> for DiscoverSettings {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Ok(settings_from(&Value::deserialize(from)?))
    }
}

impl Default for DiscoverSettings {
    /// How Discover starts out (DEFAULT_SETTINGS): the list refreshed when somebody presses
    /// refresh, and the next three songs kept ready while there is Wi-Fi. Three is what makes a
    /// tap play at once without fetching a list nobody may listen to.
    fn default() -> Self {
        DiscoverSettings { others: Map::new(), preview: None, count: 20, refresh_days: 0, ready: 3, wifi_only: true }
    }
}

impl DiscoverSettings {
    /// Which end of an artist's range to lean toward ([popularity_of] of what was stored).
    pub fn popularity(&self) -> Popularity {
        popularity_in(self.others.get("popularity"))
    }
}

/// Previews are played unless somebody has said not to (previewsOn).
pub fn previews_on(settings: &DiscoverSettings) -> bool {
    settings.preview != Some(false)
}

/// What can be chosen of Discover's settings (DISCOVER_RANGES): how many songs on the list, how
/// often it is made anew (nought by hand), how many kept ready (nought none).
pub const COUNT_RANGE: (u32, u32) = (10, 50);
pub const REFRESH_DAYS_RANGE: (u32, u32) = (0, 30);
pub const READY_RANGE: (u32, u32) = (0, 10);

/// [value] as a whole number inside [range], or None where it is not one (the phone's wholeIn,
/// ui/range.ts): a string is read as JavaScript's Number reads one, nothing but space being no
/// number.
fn whole_in(value: Option<&Value>, range: (u32, u32)) -> Option<u32> {
    let number = match value? {
        Value::String(text) => crate::sound::js_number(trim_js(text))?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    (number.fract() == 0. && number >= f64::from(range.0) && number <= f64::from(range.1)).then_some(number as u32)
}

/// Settings as they were stored, made safe to go by (settingsFrom). What was stored before
/// `ready` existed says `autoDownload` instead: on, it meant the whole list fetched ahead, and the
/// nearest thing to that now is the most that can be chosen, ten. Off was also what a fresh
/// install said, so it cannot be told from never having chosen, and is read as the default.
pub fn settings_from(value: &Value) -> DiscoverSettings {
    let empty = Map::new();
    let stored = value.as_object().unwrap_or(&empty);
    let defaults = DiscoverSettings::default();
    let mut others = stored.clone();
    for known in ["autoDownload", "preview", "count", "refreshDays", "ready", "wifiOnly"] {
        others.remove(known);
    }
    DiscoverSettings {
        others,
        // Kept only where it says something: anything but a plain no is the default, which is yes.
        preview: (stored.get("preview") == Some(&Value::Bool(false))).then_some(false),
        count: whole_in(stored.get("count"), COUNT_RANGE).unwrap_or(defaults.count),
        refresh_days: whole_in(stored.get("refreshDays"), REFRESH_DAYS_RANGE).unwrap_or(defaults.refresh_days),
        ready: whole_in(stored.get("ready"), READY_RANGE)
            .unwrap_or(if stored.get("autoDownload") == Some(&Value::Bool(true)) { READY_RANGE.1 } else { defaults.ready }),
        wifi_only: stored.get("wifiOnly").and_then(Value::as_bool).unwrap_or(defaults.wifi_only),
    }
}

/// The key a song is known by: its credit and its title, folded (songKey).
pub fn song_key(title: &str, artist: Option<&str>) -> String {
    format!("{}|{}", fold_for_match(artist.unwrap_or("")), fold_for_match(title))
}

/// What somebody listens to, as tags: which ones, how much each, and which go together (TagMix).
/// The pairs are the point: `rock` on its own is half the catalogue; `rock` together with
/// `j-pop`, because that is what the songs actually played are tagged, is a taste.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TagMix {
    pub tags: Vec<String>,
    pub weights: HashMap<String, f64>,
    pub pairs: Vec<(String, String)>,
}

/// The tag mix of songs' tags, best first, and how much each was listened to (tagMix). Only a
/// song's first four tags count: past that a tag describes the song less than whoever tagged it.
pub fn tag_mix(items: &[(Vec<String>, f64)]) -> TagMix {
    let mut single: HashMap<String, f64> = HashMap::new();
    let mut together: HashMap<String, f64> = HashMap::new();
    for (all, gain) in items {
        if !(*gain > 0.) {
            continue;
        }
        let mut tags: Vec<&String> = Vec::new();
        for tag in all {
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        tags.truncate(4);
        for (index, tag) in tags.iter().enumerate() {
            *single.entry((*tag).clone()).or_insert(0.) += gain;
            for other in &tags[index + 1..] {
                let mut pair = [tag.as_str(), other.as_str()];
                pair.sort_by(|a, b| js::order(a, b));
                *together.entry(pair.join("\n")).or_insert(0.) += gain;
            }
        }
    }
    // By weight, and by the tag's own spelling where two weigh the same, so that the same
    // listening always gives the same mix.
    let by_weight = |left: &(String, f64), right: &(String, f64)| js::by_difference(right.1 - left.1).then_with(|| js::order(&left.0, &right.0));
    let mut ordered: Vec<(String, f64)> = single.into_iter().collect();
    ordered.sort_by(by_weight);
    let top = ordered.first().map_or(1., |first| first.1);
    let mut pairs: Vec<(String, f64)> = together.into_iter().collect();
    pairs.sort_by(by_weight);
    TagMix {
        tags: ordered.iter().take(4).map(|(tag, _)| tag.clone()).collect(),
        // As a share of the most listened-to tag, so one means "as much as anything".
        weights: ordered.iter().map(|(tag, weight)| (tag.clone(), weight / top)).collect(),
        pairs: pairs
            .into_iter()
            .take(3)
            .map(|(key, _)| {
                let (one, other) = key.split_once('\n').unwrap_or((&key, ""));
                (one.to_string(), other.to_string())
            })
            .collect(),
    }
}

/// How well a song's tags sit in that mix, from nought to three (tagFit): every tag listened to
/// counts for its share, capped, or a song somebody tagged with everything would win every time.
pub fn tag_fit(tags: &[String], weights: &HashMap<String, f64>) -> f64 {
    let mut seen: Vec<&String> = Vec::new();
    let mut fit = 0.;
    for tag in tags {
        if !seen.contains(&tag) {
            seen.push(tag);
            fit += weights.get(tag).copied().unwrap_or(0.);
        }
    }
    js::min(3., fit)
}

/// Which end of an artist's range Discover leans toward (Popularity): `any` is a list drawn from
/// the single and from track nine alike, `known` asks for the hits on purpose, `deep` for the
/// opposite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Popularity {
    Known,
    #[default]
    Any,
    Deep,
}

#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub const POPULARITY_CHOICES: [Popularity; 3] = [Popularity::Known, Popularity::Any, Popularity::Deep];
#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub const DEFAULT_POPULARITY: Popularity = Popularity::Any;

/// The choice as it was stored, whatever was stored (popularityOf): read off the settings and not
/// made part of what [settings_from] insists on, so that anything unreadable in its place is
/// simply no preference.
pub fn popularity_of(settings: &Value) -> Popularity {
    popularity_in(settings.get("popularity"))
}

fn popularity_in(stored: Option<&Value>) -> Popularity {
    match stored.and_then(Value::as_str) {
        Some("known") => Popularity::Known,
        Some("deep") => Popularity::Deep,
        _ => Popularity::Any,
    }
}

/// A play of the listening history, as [taste_profile] reads one (Listen).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listen {
    pub track_id: String,
    pub artist: Option<String>,
    pub started_at: i64,
    pub seconds_played: f64,
    pub completed: i64,
}

/// A skip of the listening history (Skip).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Skip {
    pub artist: Option<String>,
    pub started_at: i64,
    pub seconds_played: f64,
    pub duration_sec: Option<f64>,
}

/// An artist and how much they were listened to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArtistScore {
    pub name: String,
    pub score: f64,
}

/// What somebody has been listening to this last month ([taste_profile]'s answer).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TasteProfile {
    pub artists: Vec<ArtistScore>,
    pub mix: TagMix,
}

/// What somebody has been listening to this last month: which artists, how much each, and the
/// tags of it (tasteProfile). A play counts for its seconds, up to ten minutes, so that a song
/// left looping overnight cannot be the whole profile, and a quarter more if it was heard to the
/// end; for half as much every fortnight it recedes; a credit of several names shares it. A skip
/// in the first seconds takes a minute and a half back off an artist, and can only take from
/// what is there: what is made of skipping somebody new is `taste`'s to say.
pub fn taste_profile(plays: &[Listen], skips: &[Skip], tags: &HashMap<String, Vec<String>>, now: i64) -> TasteProfile {
    let mut artists: Vec<ArtistScore> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut tagged: Vec<(Vec<String>, f64)> = Vec::new();
    let recent = |started: i64| started >= now - 30 * DAY && started <= now;
    let decay = |started: i64| 0.5_f64.powf((now - started) as f64 / (14 * DAY) as f64);

    for play in plays {
        if !recent(play.started_at) {
            continue;
        }
        let gain = js::min(600., js::max(0., play.seconds_played)) * decay(play.started_at) * if play.completed != 0 { 1.25 } else { 1. };
        let names = split_credit(play.artist.as_deref(), None);
        for name in &names {
            let key = fold_for_match(name);
            let share = gain / names.len() as f64;
            match at.get(&key) {
                Some(&index) => artists[index].score += share,
                None => {
                    at.insert(key, artists.len());
                    artists.push(ArtistScore { name: name.clone(), score: share });
                }
            }
        }
        tagged.push((tags.get(&play.track_id).cloned().unwrap_or_default(), gain));
    }

    for skip in skips {
        if !recent(skip.started_at) || !super::taste::is_early_skip(skip.seconds_played, skip.duration_sec) {
            continue;
        }
        for name in split_credit(skip.artist.as_deref(), None) {
            if let Some(&index) = at.get(&fold_for_match(&name)) {
                artists[index].score = js::max(0., artists[index].score - 90. * decay(skip.started_at));
            }
        }
    }

    artists.retain(|artist| artist.score > 0.);
    artists.sort_by(|left, right| js::by_difference(right.score - left.score));
    TasteProfile { artists, mix: tag_mix(&tagged) }
}

/// What a song with no recording to be found used to be told, and kept (NO_MATCH). Nothing is
/// told a sentence now: such a song is known by the queue's code for it, and the words are made
/// when they are read. The two wordings are for the lists written before that.
pub const NO_MATCH: &str = "No matching studio recording was found. Another song is taking its place.";
const NO_MATCH_BEFORE: &str = "A matching studio recording could not be found.";
/// `Failure.kt`'s name for the same thing, which is how the queue says a job came to it.
pub const NO_MATCH_CODE: &str = "ERR_DOWNLOAD_NO_MATCH";

pub fn is_no_match(error: Option<&str>) -> bool {
    error.is_some_and(|error| !error.is_empty() && (error == NO_MATCH || error.starts_with(NO_MATCH_BEFORE)))
}

/// A download that stopped only because it may not use mobile data (WAITING_WIFI): not the
/// song's fault and no reason to give its place away. Known by its code; the words only for an
/// entry stored before the code was kept with it, English there.
pub const WAITING_WIFI: &str = "ERR_DOWNLOAD_WAITING_WIFI";

pub fn is_waiting_wifi(error: Option<&str>, error_code: Option<&str>) -> bool {
    let Some(error) = error.filter(|error| !error.is_empty()) else { return false };
    match error_code.filter(|code| !code.is_empty()) {
        Some(code) => code == WAITING_WIFI,
        None => error.contains("Waiting for Wi-Fi"),
    }
}

/// What a list's chance is drawn from (Selection.edition). The same edition over the same pool
/// chooses the same songs, however often it is asked; another edition chooses others. Left out,
/// it is the edition the pool's own songs carry, and for a pool that carries none there is no
/// chance at all and the best score wins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub edition: Option<Value>,
}

/// How far chance can move a song: its score counts for between six tenths and fourteen tenths of
/// itself. Enough that two songs within a third of one another change places from one list to
/// the next, not so much that the weakest can come out above the strongest.
const LEAST_LUCK: f64 = 0.6;
const LUCK_RANGE: f64 = 0.8;

/// Which half of a list a room is asked for: one of the two, or whichever.
#[derive(Clone, Copy)]
enum Room {
    Half(bool),
    Any,
}

/// Which songs make up a list of [count], given the ones already on it (selectSongs).
///
/// [retained] are kept, in full and first. The places left are filled from [pool], and nothing in
/// [excluded] is chosen: a recording by its id, a song by its `artist|title`, the same song under
/// a looser reading of its title, and anything by an artist whose block is in the set.
///
/// The order songs are tried in is their score moved by this edition's chance, so that a refresh
/// draws again from the whole of what is good enough. Half are meant to be by artists somebody
/// already plays and half by artists new to them; where one half runs short its places go to the
/// other, because a short list is nothing anybody wants. Where the pool carries how hard each of
/// somebody's artists pulls (`share`), the places of each half are shared out between those
/// artists by it first: the artist played most leads to most. And three things keep a list from
/// being one thing over and over, each given up only when the places cannot otherwise be filled:
/// no more than two songs by one artist (one, on a list of ten); no more than a quarter of the
/// list from the neighbours of any one of somebody's artists; one place for one song, whichever
/// recording of it and however spelled. The two halves are returned taken in turn.
pub fn select_songs(pool: &[Song], retained: &[Song], count: usize, excluded: &HashSet<String>, options: &Selection) -> Vec<Song> {
    let edition = options
        .edition
        .clone()
        .or_else(|| pool.iter().find_map(|song| song.edition.clone().filter(|edition| !edition.is_null())))
        .map(|edition| edition_text(&edition));
    let per_artist = if count <= 10 { 1 } else { 2 };
    let per_seed = 2.max(count.div_ceil(4));

    // The same song by a looser reading of its title, and by the first name of its credit:
    // another catalogue's spelling of a song that was turned away is the song that was turned away.
    let mut loosely_excluded: HashSet<String> = HashSet::new();
    for key in excluded.iter().filter(|key| key.contains('|')) {
        loosely_excluded.insert(loosen_folded(key));
        loosely_excluded.insert(lead_of_folded(key));
    }

    // A song by the first name of its credit, read from the credit as written: `Halsey & SUGA`
    // folds to `halsey suga`, and only here, before the fold, can the two be told apart.
    let by_lead = |song: &Song| loosen_folded(&song_key(&song.title, Some(&lead_artist(&song.artist))));
    let key_of = |song: &Song| song_key(&song.title, Some(&song.artist));
    let seed_of = |song: &Song| fold_for_match(song.because.split(" · ").next().unwrap_or(""));

    struct Taken {
        picked: Vec<Song>,
        ids: HashSet<String>,
        keys: HashSet<String>,
        artists: HashMap<String, usize>,
        seeds: HashMap<String, usize>,
    }
    let mut taken = Taken { picked: Vec::new(), ids: HashSet::new(), keys: HashSet::new(), artists: HashMap::new(), seeds: HashMap::new() };
    let take = |taken: &mut Taken, song: &Song| {
        taken.ids.insert(song.recording_mbid.clone());
        let key = key_of(song);
        taken.keys.insert(loosen_folded(&key));
        taken.keys.insert(lead_of_folded(&key));
        taken.keys.insert(by_lead(song));
        taken.keys.insert(key);
        *taken.artists.entry(song.artist_mbid.clone()).or_insert(0) += 1;
        // Counted for the new artists only: an artist's own songs are already held to two, and
        // counting them here would leave no room for the neighbours they are the reason for.
        let seed = if song.familiar { String::new() } else { seed_of(song) };
        if !seed.is_empty() {
            *taken.seeds.entry(seed).or_insert(0) += 1;
        }
        taken.picked.push(song.clone());
    };
    for song in retained.iter().take(count) {
        take(&mut taken, song);
    }
    let known = |taken: &Taken, song: &Song| {
        let key = key_of(song);
        taken.keys.contains(&key)
            || taken.keys.contains(&loosen_folded(&key))
            || taken.keys.contains(&lead_of_folded(&key))
            || taken.keys.contains(&by_lead(song))
    };

    let mut candidates: Vec<(f64, &Song)> = pool
        .iter()
        .filter(|song| {
            let key = key_of(song);
            !(excluded.contains(&song.recording_mbid)
                || excluded.contains(&key)
                || loosely_excluded.contains(&loosen_folded(&key))
                || loosely_excluded.contains(&lead_of_folded(&key))
                || loosely_excluded.contains(&by_lead(song))
                || excluded.contains(&artist_block_id(&song.artist_mbid))
                || excluded.contains(&artist_block_key(&song.artist)))
        })
        .map(|song| {
            let draw = match &edition {
                None => song.score,
                Some(edition) => song.score * (LEAST_LUCK + LUCK_RANGE * chance(edition, &song.recording_mbid)),
            };
            (draw, song)
        })
        .collect();
    candidates.sort_by(|left, right| js::by_difference(right.0 - left.0).then_with(|| js::order(&left.1.recording_mbid, &right.1.recording_mbid)));
    let candidates: Vec<&Song> = candidates.into_iter().map(|(_, song)| song).collect();

    let quota = |half: bool| if half { count / 2 } else { count.div_ceil(2) };
    // Its own share, and never more than the list has places left: the other half may have been
    // given some of them.
    let room = |taken: &Taken, which: Room| -> i64 {
        let left = count as i64 - taken.picked.len() as i64;
        match which {
            Room::Any => left,
            Room::Half(half) => left.min(quota(half) as i64 - taken.picked.iter().filter(|song| song.familiar == half).count() as i64),
        }
    };
    let fill = |taken: &mut Taken, which: Room, artist_cap: usize, seed_cap: usize| {
        for &song in &candidates {
            if room(taken, which) <= 0 {
                return;
            }
            if let Room::Half(half) = which
                && song.familiar != half
            {
                continue;
            }
            if taken.ids.contains(&song.recording_mbid) || known(taken, song) {
                continue;
            }
            if taken.artists.get(&song.artist_mbid).copied().unwrap_or(0) >= artist_cap {
                continue;
            }
            let seed = if song.familiar { String::new() } else { seed_of(song) };
            if !seed.is_empty() && taken.seeds.get(&seed).copied().unwrap_or(0) >= seed_cap {
                continue;
            }
            take(taken, song);
        }
    };

    // Where the pool says how hard each of somebody's artists pulls, the places of each half are
    // first shared out between those artists by it (largest remainder, so they are whole places
    // and add up) and each fills its own from its own songs, in this edition's order. A new artist
    // is given one song here: one song is how somebody is met. An artist already played is given
    // two, and the one played most of all three. Whatever this leaves empty is filled below.
    if candidates.iter().any(|song| song.share.is_some()) {
        for half in [true, false] {
            let mut pulls: HashMap<String, f64> = HashMap::new();
            for song in taken.picked.iter().chain(candidates.iter().copied()) {
                let Some(share) = song.share.filter(|_| song.familiar == half) else { continue };
                let owner = seed_of(song);
                if !owner.is_empty() {
                    let pull = pulls.entry(owner).or_insert(0.);
                    *pull = js::max(*pull, share);
                }
            }
            let mut order: Vec<(String, f64)> = pulls.into_iter().collect();
            order.sort_by(|left, right| js::by_difference(right.1 - left.1).then_with(|| js::order(&left.0, &right.0)));
            let shares = share_places(&order.iter().map(|(_, pull)| *pull).collect::<Vec<_>>(), quota(half));
            let mut owed: HashMap<String, i64> = order
                .iter()
                .zip(&shares)
                .map(|((owner, _), &places)| {
                    let had = taken.picked.iter().filter(|song| song.familiar == half && seed_of(song) == *owner).count();
                    (owner.clone(), places as i64 - had as i64)
                })
                .collect();
            let favourite = order.first().map(|(owner, _)| owner.clone());
            for &song in &candidates {
                if room(&taken, Room::Half(half)) <= 0 {
                    break;
                }
                if song.familiar != half || song.share.is_none() || taken.ids.contains(&song.recording_mbid) {
                    continue;
                }
                let owner = seed_of(song);
                if owed.get(&owner).copied().unwrap_or(0) <= 0 {
                    continue;
                }
                if known(&taken, song) {
                    continue;
                }
                let most = if !half {
                    1
                } else if favourite.as_deref() == Some(owner.as_str()) && fold_for_match(&song.artist) == owner {
                    per_artist + 1
                } else {
                    per_artist
                };
                if taken.artists.get(&song.artist_mbid).copied().unwrap_or(0) >= most {
                    continue;
                }
                take(&mut taken, song);
                *owed.get_mut(&owner).expect("an owner owed places") -= 1;
            }
        }
    }
    for half in [true, false] {
        fill(&mut taken, Room::Half(half), per_artist, per_seed);
        fill(&mut taken, Room::Half(half), per_artist, count);
    }
    // Whatever one half could not fill is the other's, with the same manners.
    fill(&mut taken, Room::Any, per_artist, per_seed);
    fill(&mut taken, Room::Any, per_artist, count);
    // Only now, with nothing left that keeps to it, is the limit on songs by one artist given up:
    // given up inside each half, a half short of artists filled itself with a third and a fourth
    // song by the ones it had while the other half still held artists not heard from at all.
    for half in [true, false] {
        fill(&mut taken, Room::Half(half), count, count);
    }
    fill(&mut taken, Room::Any, count, count);

    let (familiar, novel): (Vec<Song>, Vec<Song>) = taken.picked.into_iter().partition(|song| song.familiar);
    let mut familiar = familiar.into_iter();
    let mut novel = novel.into_iter();
    let mut list = Vec::with_capacity(count);
    loop {
        let (one, other) = (familiar.next(), novel.next());
        if one.is_none() && other.is_none() {
            break;
        }
        list.extend(one);
        list.extend(other);
    }
    list
}

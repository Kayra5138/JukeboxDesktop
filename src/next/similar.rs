//! Songs from the library like the ones just listened to, for the end of the queue and for a
//! song played with similar ones: the phone's player/autoplay/library.ts (each candidate scored
//! against the songs playing by the rare tags it shares, its people, having been played beside
//! them, Discover's word that the artists are near and, faintly, its genre and years; then
//! drawn by chance in proportion), listening.ts (which songs are played together, which are
//! walked out on) and data.ts (the library as candidates, read from the shared database). The
//! desktop has no Discover, and so nothing it says of artists' nearness: that part is kept, and
//! is asked of nothing.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use crate::credit::{guests_named_in, split_credit};
use crate::identify::identify;
use crate::library::Track;
use crate::text::fold_for_match;

/// A library song as it is measured, everything about it folded (Candidate).
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: String,
    /// The first name of its credit: who it is filed under. Empty where it names nobody.
    pub lead: String,
    /// Every name on it: the credit's, the record's own artist, the guests its title names.
    pub names: Vec<String>,
    pub album_artist: String,
    pub tags: Vec<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
}

/// What the scoring is handed besides the candidates and the seeds (Context).
#[derive(Default)]
pub struct Context {
    /// How rare each tag is across the library: log(songs / (1 + songs with it)).
    pub idf: HashMap<String, f64>,
    /// How often each song was played beside each other in one sitting.
    pub together: HashMap<String, Vec<(String, f64)>>,
    /// How near Discover says two artists are, by folded name both ways round.
    pub near: HashMap<String, Vec<(String, f64)>>,
    /// How reliably each song is walked out on, nought to one.
    pub skip_rate: HashMap<String, f64>,
}

pub const SAME_ARTIST: f64 = 2.5;
pub const SHARED_NAME: f64 = 1.2;
pub const TOGETHER: f64 = 1.5;
pub const TOGETHER_FULL: f64 = 3.;
pub const NEAR: f64 = 1.;
pub const SAME_GENRE: f64 = 0.6;
pub const CLOSE_YEAR: f64 = 0.25;
pub const YEARS: i64 = 3;
pub const SKIP_PENALTY: f64 = 0.6;
pub const AGAIN: f64 = 0.3;
/// How many of the best a batch is drawn from (DRAW_FROM).
pub const DRAW_FROM: usize = 30;

/// A weight added to a key in a map kept in the order keys come (the phone's Map; the order
/// does not change a score, only the sums' order, which is kept as the phone adds them).
fn bump(map: &mut HashMap<String, f64>, key: &str, by: f64) {
    if !key.is_empty() {
        *map.entry(key.to_string()).or_insert(0.) += by;
    }
}

/// [items] each once, in the order they first come (`new Set`).
fn once<'a>(items: impl IntoIterator<Item = &'a String>) -> Vec<&'a String> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|item| seen.insert(item.as_str())).collect()
}

/// Every candidate's score against the seeds, best first, none that scores nothing
/// (scoreLibrary). The seeds are folded into one profile first, so that the library is gone
/// through once.
pub fn score_library<'a>(
    candidates: &'a [Candidate],
    seeds: &[(&Candidate, f64)],
    context: &Context,
    excluded: &HashSet<String>,
    last_batch: &HashSet<String>,
) -> Vec<(&'a Candidate, f64)> {
    let mut tag_weight = HashMap::new();
    let mut lead_weight = HashMap::new();
    let mut name_weight = HashMap::new();
    let mut together_weight = HashMap::new();
    let mut near_weight = HashMap::new();
    let mut genre_weight = HashMap::new();
    let mut years: Vec<(i64, f64)> = Vec::new();
    for &(seed, weight) in seeds {
        if !(weight > 0.) {
            continue;
        }
        for tag in once(&seed.tags) {
            let rarity = context.idf.get(tag).copied().unwrap_or(0.);
            if rarity > 0. {
                bump(&mut tag_weight, tag, weight * rarity);
            }
        }
        bump(&mut lead_weight, &seed.lead, weight);
        for name in once(seed.names.iter().chain(std::iter::once(&seed.album_artist))) {
            bump(&mut name_weight, name, weight);
        }
        for (id, times) in context.together.get(&seed.id).into_iter().flatten() {
            bump(&mut together_weight, id, weight * (times / TOGETHER_FULL).min(1.));
        }
        for name in &seed.names {
            for (other, nearness) in context.near.get(name).into_iter().flatten() {
                bump(&mut near_weight, other, weight * nearness);
            }
        }
        if let Some(genre) = seed.genre.as_deref().filter(|g| !g.is_empty()) {
            bump(&mut genre_weight, genre, weight);
        }
        if let Some(year) = seed.year {
            years.push((year, weight));
        }
    }
    let of = |map: &HashMap<String, f64>, key: &str| map.get(key).copied().unwrap_or(0.);

    let mut scored = Vec::new();
    for candidate in candidates {
        if excluded.contains(&candidate.id) {
            continue;
        }
        let mut tags = 0.;
        for tag in once(&candidate.tags) {
            tags += of(&tag_weight, tag);
        }
        // Over the root of how many tags it has: the best described do not win by having more.
        tags /= (candidate.tags.len().max(1) as f64).sqrt();
        let lead = if candidate.lead.is_empty() { 0. } else { of(&lead_weight, &candidate.lead) };
        let mut shared: f64 = 0.;
        for name in once(candidate.names.iter().chain(std::iter::once(&candidate.album_artist))) {
            shared = shared.max(of(&name_weight, name));
        }
        // The same artist and a shared name are mostly one fact: only what the second adds.
        let people = SAME_ARTIST * lead + SHARED_NAME * (shared - lead).max(0.);
        let together = TOGETHER * of(&together_weight, &candidate.id);
        let mut near: f64 = 0.;
        for name in &candidate.names {
            near = near.max(of(&near_weight, name));
        }
        let genre = candidate.genre.as_deref().filter(|g| !g.is_empty()).map_or(0., |g| SAME_GENRE * of(&genre_weight, g));
        let mut era = 0.;
        if let Some(year) = candidate.year {
            for &(seed_year, weight) in &years {
                if (seed_year - year).abs() <= YEARS {
                    era += CLOSE_YEAR * weight;
                }
            }
        }
        let mut score = tags + people + together + NEAR * near + genre + era;
        if !(score > 0.) {
            continue;
        }
        score *= 1. - SKIP_PENALTY * context.skip_rate.get(&candidate.id).copied().unwrap_or(0.);
        if last_batch.contains(&candidate.id) {
            score *= AGAIN;
        }
        if score > 0. {
            scored.push((candidate, score));
        }
    }
    // Best first, then by id as JavaScript compares strings.
    scored.sort_by(|(a, x), (b, y)| {
        y.partial_cmp(x).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.id.encode_utf16().cmp(b.id.encode_utf16()))
    });
    scored
}

/// A batch of [count] drawn from the best [DRAW_FROM] by chance in proportion to score
/// (drawBatch): never two by one artist in a row, counting the song it follows ([after]), never
/// more than a quarter of it by one artist; short rather than breaking either.
pub fn draw_batch<'a>(scored: &[(&'a Candidate, f64)], count: usize, after: Option<&str>, random: &mut dyn FnMut() -> f64) -> Vec<&'a Candidate> {
    let mut pool: Vec<(&Candidate, f64)> = scored.iter().take(DRAW_FROM).copied().collect();
    let per_artist = 2usize.max(count.div_ceil(4));
    let mut by_artist: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    let mut last: Option<String> = after.map(str::to_string);
    while out.len() < count && !pool.is_empty() {
        let open: Vec<usize> = (0..pool.len())
            .filter(|&at| {
                let lead = pool[at].0.lead.as_str();
                lead.is_empty() || (Some(lead) != last.as_deref() && by_artist.get(lead).copied().unwrap_or(0) < per_artist)
            })
            .collect();
        if open.is_empty() {
            break;
        }
        let total = open.iter().fold(0., |sum, &at| sum + pool[at].1);
        let mut ticket = random() * total;
        let mut chosen = *open.last().expect("open is not empty");
        for &at in &open {
            ticket -= pool[at].1;
            if ticket < 0. {
                chosen = at;
                break;
            }
        }
        let (candidate, _) = pool.remove(chosen);
        out.push(candidate);
        if !candidate.lead.is_empty() {
            *by_artist.entry(candidate.lead.as_str()).or_insert(0) += 1;
        }
        last = (!candidate.lead.is_empty()).then(|| candidate.lead.clone());
    }
    out
}

/// How much each of the last few songs counts as a seed (SEED_WEIGHTS): the one playing most,
/// the two before it less, the three still to come a little.
const SEED_CURRENT: f64 = 1.;
const SEED_BEFORE: [f64; 2] = [0.6, 0.35];
const SEED_AFTER: f64 = 0.4;
const SEED_AFTER_COUNT: usize = 3;

/// Which songs of [queue] the batch is to be like, with how much each counts (seedsOf): places
/// in the queue, each song once.
pub fn seeds_of<T>(queue: &[T], current: usize, id_of: impl Fn(&T) -> &str) -> Vec<(usize, f64)> {
    let mut seeds: Vec<(usize, f64)> = Vec::new();
    let mut at = |index: isize, weight: f64| {
        let Some(track) = usize::try_from(index).ok().and_then(|i| queue.get(i)) else { return };
        if !seeds.iter().any(|&(seen, _)| id_of(&queue[seen]) == id_of(track)) {
            seeds.push((index as usize, weight));
        }
    };
    let current = current as isize;
    at(current, SEED_CURRENT);
    for (back, weight) in SEED_BEFORE.iter().enumerate() {
        at(current - 1 - back as isize, *weight);
    }
    for ahead in 1..=SEED_AFTER_COUNT {
        at(current + ahead as isize, SEED_AFTER);
    }
    seeds
}

/// A listen as it is read for this (ListenRow).
#[derive(Debug, Clone)]
pub struct Listen {
    pub track: String,
    pub started_at: i64,
    pub seconds_played: f64,
}

/// How long a gap between one listen ending and the next beginning still makes them one
/// sitting (SITTING_GAP_MS).
pub const SITTING_GAP_MS: f64 = 15. * 60_000.;

/// For each song, how often each other was played straight after or before it in one sitting,
/// both ways round, the same song twice in a row not a pairing (listenedTogether).
pub fn listened_together(rows: &[Listen]) -> HashMap<String, Vec<(String, f64)>> {
    let mut ordered: Vec<&Listen> = rows.iter().collect();
    ordered.sort_by_key(|row| row.started_at);
    let mut pairs: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    let mut count = |from: &str, to: &str| {
        let row = pairs.entry(from.to_string()).or_default();
        match row.iter_mut().find(|(id, _)| id == to) {
            Some((_, n)) => *n += 1.,
            None => row.push((to.to_string(), 1.)),
        }
    };
    for pair in ordered.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        if before.track == after.track {
            continue;
        }
        let ended = before.started_at as f64 + before.seconds_played.max(0.) * 1000.;
        if after.started_at as f64 - ended > SITTING_GAP_MS {
            continue;
        }
        count(&before.track, &after.track);
        count(&after.track, &before.track);
    }
    pairs
}

/// Fewer endings than this and nothing is said of a song's habit (HABIT).
pub const HABIT: u32 = 3;

/// How reliably each song is walked out on: its skips over its skips and its listens heard to
/// the end, where it has [HABIT] of them (skipRates).
pub fn skip_rates(completed: &HashMap<String, u32>, skipped: &HashMap<String, u32>) -> HashMap<String, f64> {
    let mut rates = HashMap::new();
    for (id, &skips) in skipped {
        let ends = skips + completed.get(id).copied().unwrap_or(0);
        if ends >= HABIT {
            rates.insert(id.clone(), f64::from(skips) / f64::from(ends));
        }
    }
    rates
}

/// Names on a great many records that say nothing about any of them (NOBODY).
const NOBODY: [&str; 7] = ["various artists", "various", "va", "unknown artist", "unknown", "<unknown>", "artist"];

/// A name folded, nobody's name nothing (foldName).
pub fn fold_name(name: Option<&str>) -> String {
    let folded = fold_for_match(name.unwrap_or(""));
    if NOBODY.contains(&folded.as_str()) { String::new() } else { folded }
}

/// What a song is measured by besides its tags: its genre and year, where they are known.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub tags: Vec<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
}

/// A song as the scoring measures it (candidateOf): who it is by, from its name where its tags
/// say nobody, as a download is named; everybody on it; its tags in small letters.
pub fn candidate_of(id: &str, title: &str, artist: Option<&str>, album_artist: Option<&str>, known: &Known) -> Candidate {
    let credit = match artist {
        Some(artist) => Some(artist.to_string()),
        None => identify(title, None).artist,
    };
    let mut names: Vec<String> = split_credit(credit.as_deref(), None)
        .into_iter()
        .chain(guests_named_in(Some(title)))
        .chain(split_credit(album_artist, None))
        .map(|name| fold_name(Some(&name)))
        .filter(|name| !name.is_empty())
        .collect();
    let mut seen = HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    Candidate {
        id: id.to_string(),
        lead: fold_name(split_credit(credit.as_deref(), None).first().map(String::as_str)),
        names,
        album_artist: fold_name(album_artist),
        tags: known.tags.iter().map(|tag| tag.to_lowercase()).collect(),
        genre: known.genre.as_deref().filter(|g| !g.is_empty()).map(|g| fold_name(Some(g))),
        year: known.year,
    }
}

/// The library as candidates, and how rare each tag is in it (libraryIndex).
pub struct LibraryIndex {
    pub candidates: Vec<Candidate>,
    pub by_id: HashMap<String, usize>,
    pub idf: HashMap<String, f64>,
}

impl LibraryIndex {
    pub fn of(candidates: Vec<Candidate>) -> LibraryIndex {
        let mut holding: HashMap<&str, usize> = HashMap::new();
        for candidate in &candidates {
            for tag in once(&candidate.tags) {
                *holding.entry(tag).or_insert(0) += 1;
            }
        }
        let mut idf = HashMap::new();
        for (tag, count) in holding {
            // Nought or less for a tag on nearly everything, which then says nothing.
            let rarity = (candidates.len() as f64 / (1 + count) as f64).ln();
            if rarity > 0. {
                idf.insert(tag.to_string(), rarity);
            }
        }
        let by_id = candidates.iter().enumerate().map(|(at, c)| (c.id.clone(), at)).collect();
        LibraryIndex { candidates, by_id, idf }
    }

    pub fn get(&self, id: &str) -> Option<&Candidate> {
        self.by_id.get(id).map(|&at| &self.candidates[at])
    }
}

/// How far back the history is read for songs played together, and how much of it at most.
const TOGETHER_DAYS: i64 = 365;
const TOGETHER_ROWS: i64 = 20_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// What the shared database says of the library besides the files (data.ts): each song's tags,
/// genre and year, which songs are played together and which walked out on. Read once for a
/// batch; the phone keeps it half an hour, the desktop reads it when a batch is wanted, a few
/// queries along indexes.
pub fn read_known(database: &Connection) -> HashMap<String, Known> {
    let mut known: HashMap<String, Known> = HashMap::new();
    if let Ok(tags) = crate::lists::store::tags(database) {
        for (id, tags) in tags {
            known.entry(id).or_default().tags = tags;
        }
    }
    if let Ok(metadata) = crate::lists::store::genres_and_years(database) {
        for (id, (genre, year)) in metadata {
            let entry = known.entry(id).or_default();
            entry.genre = genre;
            entry.year = year;
        }
    }
    known
}

/// Which songs are played together and which are walked out on, as of [now].
pub fn read_context(database: &Connection, idf: HashMap<String, f64>, now: i64) -> Context {
    let rows: Vec<Listen> = database
        .prepare("SELECT track_id, started_at, seconds_played FROM plays WHERE started_at >= ? ORDER BY started_at DESC LIMIT ?")
        .and_then(|mut query| {
            query
                .query_map(rusqlite::params![now - TOGETHER_DAYS * DAY_MS, TOGETHER_ROWS], |row| {
                    Ok(Listen { track: row.get(0)?, started_at: row.get(1)?, seconds_played: row.get::<_, Option<f64>>(2)?.unwrap_or(0.) })
                })?
                .collect()
        })
        .unwrap_or_default();
    let counted = |sql: &str| -> HashMap<String, u32> {
        database
            .prepare(sql)
            .and_then(|mut query| query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)))?.collect())
            .unwrap_or_default()
    };
    let completed = counted("SELECT track_id, COUNT(*) AS n FROM plays WHERE completed = 1 GROUP BY track_id");
    let skipped = counted("SELECT track_id, COUNT(*) AS n FROM skips GROUP BY track_id");
    Context { idf, together: listened_together(&rows), near: HashMap::new(), skip_rate: skip_rates(&completed, &skipped) }
}

/// The songs played since [since], which are not offered again so soon (playedSince).
pub fn played_since(database: &Connection, since: i64) -> HashSet<String> {
    database
        .prepare("SELECT DISTINCT track_id FROM plays WHERE started_at >= ?")
        .and_then(|mut query| query.query_map([since], |row| row.get::<_, String>(0))?.collect())
        .unwrap_or_default()
}

/// A batch of songs like those around [current] in [queue], for its end (pick, the library's
/// part): [wanted] of the library's [music] (no tapes), none already in the queue or played in
/// the last day, the last batch held back, spread so that no artist follows themself after the
/// queue's last song. [similar] is a queue begun as similar songs, which is not to stand empty:
/// where too little is known, the rest from the library at random, spread (the phone says so
/// over them, where the desktop has no heading over the picks yet).
pub struct Picked {
    pub tracks: Vec<Track>,
}

#[allow(clippy::too_many_arguments, reason = "the phone's pick is handed as much")]
pub fn pick(
    music: &[Track],
    known: &HashMap<String, Known>,
    database: Option<&Connection>,
    queue: &[Track],
    current: usize,
    wanted: usize,
    similar: bool,
    last_batch: &HashSet<String>,
    now: i64,
    random: &mut dyn FnMut() -> f64,
) -> Picked {
    let none = Known::default();
    let candidate = |track: &Track| {
        candidate_of(&track.id, &track.title, track.artist.as_deref(), track.album_artist.as_deref(), known.get(&track.id).unwrap_or(&none))
    };
    let index = LibraryIndex::of(music.iter().map(candidate).collect());
    let queued: HashSet<String> = queue.iter().map(|track| track.id.clone()).collect();
    let played = database.map(|db| played_since(db, now - DAY_MS)).unwrap_or_default();
    let outside: Vec<Candidate> = queue.iter().filter(|t| index.get(&t.id).is_none()).map(candidate).collect();
    let of = |track: &Track| index.get(&track.id).or_else(|| outside.iter().find(|c| c.id == track.id));
    let seeds: Vec<(&Candidate, f64)> =
        seeds_of(queue, current, |t| t.id.as_str()).into_iter().filter_map(|(at, weight)| Some((of(&queue[at])?, weight))).collect();
    let after = queue.last().and_then(of).map(|c| c.lead.clone()).filter(|lead| !lead.is_empty());
    let mut familiar: Vec<&Candidate> = Vec::new();
    if wanted > 0 {
        let context = match database {
            Some(db) => read_context(db, index.idf.clone(), now),
            None => Context { idf: index.idf.clone(), ..Context::default() },
        };
        let excluded: HashSet<String> = queued.union(&played).cloned().collect();
        let scored = score_library(&index.candidates, &seeds, &context, &excluded, last_batch);
        familiar = draw_batch(&scored, wanted, after.as_deref(), random);
    }
    let by_id: HashMap<&str, &Track> = music.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut known_tracks: Vec<Track> = familiar.iter().filter_map(|c| by_id.get(c.id.as_str()).map(|t| (*t).clone())).collect();
    if similar && known_tracks.len() < wanted {
        let mut taken: HashSet<&str> = queued.iter().chain(played.iter()).map(String::as_str).collect();
        taken.extend(known_tracks.iter().map(|t| t.id.as_str()));
        let open: Vec<Track> = music.iter().filter(|t| !taken.contains(t.id.as_str())).cloned().collect();
        let mut rest = super::shuffle::spread_shuffle(&open, |t| super::shuffle::artist_key(t.artist.as_deref()), None, random);
        rest.truncate(wanted - known_tracks.len());
        known_tracks.extend(rest);
    }
    let leads: HashMap<&str, &str> = familiar.iter().map(|c| (c.id.as_str(), c.lead.as_str())).collect();
    let lead_of = |track: &Track| {
        leads.get(track.id.as_str()).map_or_else(|| fold_name(split_credit(track.artist.as_deref(), None).first().map(String::as_str)), |l| l.to_string())
    };
    let tracks = super::plan::apart(known_tracks, lead_of, after);
    Picked { tracks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::next::tests::{data, minstd};

    fn library() -> serde_json::Value {
        data()["library"].clone()
    }

    fn candidates() -> Vec<Candidate> {
        library()["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                let known = Known {
                    tags: serde_json::from_value(t["tags"].clone()).unwrap(),
                    genre: t["genre"].as_str().map(str::to_string),
                    year: t["year"].as_i64(),
                };
                candidate_of(t["id"].as_str().unwrap(), t["title"].as_str().unwrap(), t["artist"].as_str(), t["albumArtist"].as_str(), &known)
            })
            .collect()
    }

    /// The library as candidates, and the rarity of its tags, as the phone made them.
    #[test]
    fn measures_songs_as_the_phone_does() {
        let library = library();
        for (mine, phone) in candidates().iter().zip(library["candidates"].as_array().unwrap()) {
            let names: Vec<String> = serde_json::from_value(phone["names"].clone()).unwrap();
            let tags: Vec<String> = serde_json::from_value(phone["tags"].clone()).unwrap();
            assert_eq!(
                (mine.id.as_str(), mine.lead.as_str(), &mine.names, mine.album_artist.as_str(), &mine.tags, mine.genre.as_deref(), mine.year),
                (phone["id"].as_str().unwrap(), phone["lead"].as_str().unwrap(), &names, phone["albumArtist"].as_str().unwrap(), &tags, phone["genre"].as_str(), phone["year"].as_i64()),
            );
        }
        let index = LibraryIndex::of(candidates());
        let phone: Vec<(String, f64)> = serde_json::from_value(library["idf"].clone()).unwrap();
        assert_eq!(index.idf.len(), phone.len());
        for (tag, rarity) in phone {
            assert!((index.idf[&tag] - rarity).abs() < 1e-12, "{tag}");
        }
    }

    /// Which songs are played together and walked out on, from the phone's made-up history.
    #[test]
    fn reads_the_history_as_the_phone_does() {
        let library = library();
        let rows: Vec<Listen> = library["listens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Listen { track: r["track_id"].as_str().unwrap().into(), started_at: r["started_at"].as_i64().unwrap(), seconds_played: r["seconds_played"].as_f64().unwrap() })
            .collect();
        let together = listened_together(&rows);
        let phone: Vec<(String, Vec<(String, f64)>)> = serde_json::from_value(library["together"].clone()).unwrap();
        assert_eq!(together.len(), phone.len());
        for (id, row) in phone {
            assert_eq!(together[&id], row, "{id}");
        }
        let counts = |key: &str| -> HashMap<String, u32> { serde_json::from_value::<Vec<(String, u32)>>(library[key].clone()).unwrap().into_iter().collect() };
        let rates = skip_rates(&counts("completed"), &counts("skipped"));
        let phone: HashMap<String, f64> = serde_json::from_value::<Vec<(String, f64)>>(library["skipRate"].clone()).unwrap().into_iter().collect();
        assert_eq!(rates, phone);
    }

    /// Each made-up queue's seeds, scores and drawn batches, as the phone worked them out.
    #[test]
    fn picks_as_the_phone_does() {
        let library = library();
        let index = LibraryIndex::of(candidates());
        let rows: Vec<Listen> = library["listens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Listen { track: r["track_id"].as_str().unwrap().into(), started_at: r["started_at"].as_i64().unwrap(), seconds_played: r["seconds_played"].as_f64().unwrap() })
            .collect();
        let counts = |key: &str| -> HashMap<String, u32> { serde_json::from_value::<Vec<(String, u32)>>(library[key].clone()).unwrap().into_iter().collect() };
        let near: Vec<(String, Vec<(String, f64)>)> = serde_json::from_value(library["near"].clone()).unwrap();
        let seed = library["seed"].as_u64().unwrap();
        for case in library["picks"].as_array().unwrap() {
            let queue: Vec<String> = serde_json::from_value(case["queue"].clone()).unwrap();
            let at = case["at"].as_u64().unwrap() as usize;
            let seeds: Vec<(&Candidate, f64)> =
                seeds_of(&queue, at, |id| id.as_str()).into_iter().map(|(i, w)| (index.get(&queue[i]).unwrap(), w)).collect();
            let phone_seeds: Vec<(String, f64)> = serde_json::from_value(case["seeds"].clone()).unwrap();
            assert_eq!(seeds.iter().map(|(c, w)| (c.id.clone(), *w)).collect::<Vec<_>>(), phone_seeds, "{case}");
            let context = Context {
                idf: index.idf.clone(),
                together: listened_together(&rows),
                near: if case["near"] == true { near.iter().cloned().collect() } else { HashMap::new() },
                skip_rate: skip_rates(&counts("completed"), &counts("skipped")),
            };
            let excluded: HashSet<String> = serde_json::from_value(case["excluded"].clone()).unwrap();
            let last: HashSet<String> = serde_json::from_value(case["lastBatch"].clone()).unwrap();
            let scored = score_library(&index.candidates, &seeds, &context, &excluded, &last);
            let phone: Vec<(String, f64)> = serde_json::from_value(case["scored"].clone()).unwrap();
            assert_eq!(scored.len(), phone.len(), "{case}");
            for ((mine, score), (id, theirs)) in scored.iter().zip(&phone) {
                assert_eq!(&mine.id, id, "{case}");
                assert!((score - theirs).abs() < 1e-12, "{id}: {score} {theirs}");
            }
            let after = index.get(queue.last().unwrap()).map(|c| c.lead.clone()).filter(|l| !l.is_empty());
            for drawn in case["drawn"].as_array().unwrap() {
                let count = drawn[0].as_u64().unwrap();
                let ids: Vec<String> = draw_batch(&scored, count as usize, after.as_deref(), &mut minstd(seed + count)).iter().map(|c| c.id.clone()).collect();
                let phone: Vec<String> = serde_json::from_value(drawn[1].clone()).unwrap();
                assert_eq!(ids, phone, "{count} {case}");
            }
        }
    }
}

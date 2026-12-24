//! Discover's foundation held to the phone's own answers (data/discover/foundation-*.json, written
//! by scripts/discover/foundation.mjs from the phone's code, on the cases of its own tests and
//! more): what a title says of a take, what was said of an artist and whose neighbours are looked
//! at, how near two artists are, the settings, the tags, the month's listening, which songs make a
//! list, why a song is on it in every language, which download is another song and which video is
//! the song, the ranking of suggestions, which of an artist's songs are offered, Deezer's answers
//! read, and which thirty seconds go with a song. Numbers are held to a millionth of a millionth:
//! a power or a root may differ by a last digit between V8 and the system, and serde_json reads
//! a written number back to the nearest double or to the one beside it; everything else is held
//! to the letter.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::chance::{chance, edition_text, seeded_random};
use super::deezer::{DeezerArtist, DeezerTrack, read_artists, read_tracks};
use super::nearness::{filed_near, listened_near, share_places, together};
use super::policy::{
    Listen, Popularity, Selection, Skip, TagMix, is_no_match, is_waiting_wifi, popularity_of, previews_on, select_songs, settings_from,
    song_key, tag_fit, tag_mix, taste_profile,
};
use super::preview::{is_preview_address, pick_preview, preview_query, shop_track_of};
use super::rank::{Suggested, owned_artists, rank_suggestions, weigh_seeds};
use super::song::Song;
use super::songs::{
    Issued, Offer, Placed, Played, Recording, artist_name, first_songs, first_stretch, is_shop_song, listened_offers, more_songs,
    read_issued, recording_take, shop_offers, shop_song_id, shop_songs, shop_take,
};
use super::taste::{
    Amount, ExclusionRow, ExclusionStore, Feedback, SeedInput, Standing, block_artist_in, blocked_artists_in, by_artist, choose_seeds,
    feedback_from, is_early_skip, standing_of, standings, unblock_artist_in,
};
use super::variants::{
    another_take, doubtful_record, is_nobody, is_song_length, is_talk, lead_artist, lead_of_folded, loose_song_key, loosen_folded,
    plain_title, record_of_takes,
};
use super::verify::{
    Labelled, found_another, is_suspect, library_mistakes, name_of_video, names_another, names_song, right_key, tagged_as, wrong_finds,
};
use super::video::{Wanted, choose_video, find_query, in_other_writing};
use super::why::{Why, explain_entry_in, explain_in, nearness_word_in, words_in};
use crate::lookup::placement::placement_of;

fn phone(part: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("data/discover/foundation-{part}.json"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} reads", path.display()))).unwrap()
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{value} reads: {error}"))
}

/// The same number, to a millionth of a millionth of itself: what a power or a root may differ
/// by between V8's arithmetic and the system's.
fn close(mine: f64, phones: f64) -> bool {
    mine == phones || (mine - phones).abs() <= 1e-12 * mine.abs().max(phones.abs()).max(1.)
}

fn strings(value: &Value) -> Vec<String> {
    read(value)
}

fn popularity(value: &Value) -> Popularity {
    read(value)
}

/// Where [one] is in [all], by identity: which of what was handed in came back.
fn place_in<T>(all: &[T], one: &T) -> i64 {
    all.iter().position(|each| std::ptr::eq(each, one)).map_or(-1, |at| at as i64)
}

/* variants */

#[test]
fn tells_a_take_and_a_record_as_the_phone_does() {
    let phone = phone("variants");
    for case in phone["anotherTake"].as_array().unwrap() {
        assert_eq!(another_take(case[0].as_str().unwrap()).as_deref(), case[1].as_str(), "{case}");
    }
    for case in phone["records"].as_array().unwrap() {
        assert_eq!(record_of_takes(case[0].as_str()), case[1].as_bool().unwrap(), "{case}");
        assert_eq!(doubtful_record(case[0].as_str()).as_deref(), case[2].as_str(), "{case}");
    }
    for case in phone["talk"].as_array().unwrap() {
        assert_eq!(is_talk(&strings(&case[0])), case[1].as_bool().unwrap(), "{case}");
    }
    for case in phone["nobody"].as_array().unwrap() {
        assert_eq!(is_nobody(case[0].as_str().unwrap()), case[1].as_bool().unwrap(), "{case}");
    }
    for case in phone["lead"].as_array().unwrap() {
        assert_eq!(lead_artist(case[0].as_str().unwrap_or("")), case[1].as_str().unwrap(), "{case}");
    }
    for case in phone["looseKeys"].as_array().unwrap() {
        assert_eq!(loose_song_key(case[0].as_str().unwrap(), case[1].as_str()), case[2].as_str().unwrap(), "{case}");
    }
    for case in phone["folded"].as_array().unwrap() {
        let key = case[0].as_str().unwrap();
        assert_eq!(loosen_folded(key), case[1].as_str().unwrap(), "{case}");
        assert_eq!(lead_of_folded(key), case[2].as_str().unwrap(), "{case}");
    }
    for case in phone["lengths"].as_array().unwrap() {
        assert_eq!(is_song_length(case[0].as_f64()), case[1].as_bool().unwrap(), "{case}");
    }
    for case in phone["plain"].as_array().unwrap() {
        assert_eq!(plain_title(case[0].as_str().unwrap(), case[1].as_str()), case[2].as_str().unwrap(), "{case}");
    }
}

/* taste, and chance under it */

fn same_standings(mine: &HashMap<String, Standing>, phones: &Value, case: &Value) {
    let phones = phones.as_object().unwrap();
    assert_eq!(mine.len(), phones.len(), "{case}");
    for (key, said) in phones {
        let standing = mine.get(key).unwrap_or_else(|| panic!("{key} in {case}"));
        assert_eq!(standing.name, said["name"].as_str().unwrap(), "{case}");
        for (count, field) in [(standing.kept, "kept"), (standing.excluded, "excluded"), (standing.skipped, "skipped"), (standing.finished, "finished")] {
            assert_eq!(u64::from(count), said[field].as_u64().unwrap(), "{field} of {case}");
        }
        assert!(close(standing.factor, said["factor"].as_f64().unwrap()), "{} against {said}", standing.factor);
        assert_eq!((standing.out, standing.blocked), (said["out"].as_bool().unwrap(), said["blocked"].as_bool().unwrap()), "{case}");
    }
}

/// The phone's test's table: a row put in place of one with its id, at the end.
#[derive(Default)]
struct Table(Vec<ExclusionRow>);

impl ExclusionStore for Table {
    fn all(&self) -> Vec<ExclusionRow> {
        self.0.clone()
    }
    fn put(&mut self, row: ExclusionRow) {
        self.0.retain(|kept| kept.id != row.id);
        self.0.push(row);
    }
    fn remove(&mut self, id: &str) {
        self.0.retain(|kept| kept.id != id);
    }
}

#[test]
fn reads_what_was_said_of_artists_as_the_phone_does() {
    let phone = phone("taste");
    let now = phone["now"].as_i64().unwrap();
    for case in phone["standings"].as_array().unwrap() {
        let feedback: Vec<Feedback> = read(&case["feedback"]);
        same_standings(&standings(&feedback, case["now"].as_i64().unwrap()), &case["standings"], &case["feedback"]);
    }
    for case in phone["standingOf"].as_array().unwrap() {
        let all = standings(&read::<Vec<Feedback>>(&case["feedback"]), now);
        let credits: Vec<Option<&str>> = case["credits"].as_array().unwrap().iter().map(Value::as_str).collect();
        let counted = standing_of(&all, &credits);
        assert!(close(counted.factor, case["counted"]["factor"].as_f64().unwrap()), "{case}");
        assert_eq!(counted.out, case["counted"]["out"].as_bool().unwrap(), "{case}");
    }

    let mut table = Table(read(&phone["table"]["start"]));
    for step in phone["table"]["ledger"].as_array().unwrap() {
        let name = step["step"][1].as_str().unwrap();
        match step["step"][0].as_str().unwrap() {
            "block" => block_artist_in(&mut table, name, step["step"][2].as_str()),
            _ => unblock_artist_in(&mut table, name),
        }
        assert_eq!(serde_json::to_value(&table.0).unwrap(), step["rows"], "{step}");
        assert_eq!(serde_json::to_value(blocked_artists_in(&table)).unwrap(), step["blocked"], "{step}");
    }
    let rows: Vec<ExclusionRow> = read(&phone["feedbackFrom"]["rows"]);
    assert_eq!(serde_json::to_value(feedback_from(&rows)).unwrap(), phone["feedbackFrom"]["said"]);
    for case in phone["earlySkips"].as_array().unwrap() {
        assert_eq!(is_early_skip(case[0].as_f64().unwrap(), case[1].as_f64()), case[2].as_bool().unwrap(), "{case}");
    }
}

#[test]
fn chooses_whose_neighbours_to_look_at_as_the_phone_does() {
    let phone = phone("taste");
    let now = phone["now"].as_i64().unwrap();
    let amounts = |rows: &Value, field: &str| -> Vec<Amount> {
        rows.as_array().unwrap().iter().map(|row| Amount { name: row["name"].as_str().unwrap().into(), amount: row[field].as_f64().unwrap() }).collect()
    };
    for case in phone["seeds"].as_array().unwrap() {
        let input = &case["input"];
        let all = standings(&read::<Vec<Feedback>>(&input["feedback"]), now);
        let (recent, all_time, library) = (amounts(&input["recent"], "score"), amounts(&input["allTime"], "seconds"), amounts(&input["library"], "tracks"));
        let kept = strings(&input["kept"]);
        let edition = edition_text(&input["edition"]);
        let seeds = choose_seeds(&SeedInput {
            recent: &recent,
            kept: &kept,
            all_time: &all_time,
            library: &library,
            standings: &all,
            limit: input["limit"].as_u64().unwrap() as usize,
            edition: &edition,
        });
        let said = case["seeds"].as_array().unwrap();
        assert_eq!(seeds.len(), said.len(), "{input}");
        for (seed, said) in seeds.iter().zip(said) {
            assert_eq!((seed.name.as_str(), serde_json::to_value(seed.source).unwrap()), (said["name"].as_str().unwrap(), said["source"].clone()), "{input}");
            assert!(close(seed.weight, said["weight"].as_f64().unwrap()), "{} against {said}", seed.weight);
        }
    }

    let rows = phone["byArtist"]["rows"].as_array().unwrap();
    let split = |credit: Option<&str>| credit.unwrap_or("").split(", ").filter(|name| !name.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let totals: Vec<(String, f64)> = by_artist(rows, |row| row["artist"].as_str(), |row| row["seconds"].as_f64().unwrap(), split)
        .into_iter()
        .map(|total| (total.name, total.amount))
        .collect();
    let said: Vec<(String, f64)> =
        phone["byArtist"]["totals"].as_array().unwrap().iter().map(|total| (total["name"].as_str().unwrap().into(), total["amount"].as_f64().unwrap())).collect();
    assert_eq!(totals.len(), said.len());
    for (mine, phones) in totals.iter().zip(&said) {
        assert!(mine.0 == phones.0 && close(mine.1, phones.1), "{mine:?} against {phones:?}");
    }

    for case in phone["chance"].as_array().unwrap() {
        assert!(close(chance(&edition_text(&case[0]), case[1].as_str().unwrap()), case[2].as_f64().unwrap()), "{case}");
    }
    for case in phone["seeded"].as_array().unwrap() {
        let mut next = seeded_random(&edition_text(&case[0]));
        let run: Vec<f64> = (0..5).map(|_| next()).collect();
        assert!(run.iter().zip(read::<Vec<f64>>(&case[1])).all(|(mine, phones)| close(*mine, phones)), "{case}");
    }
}

/* nearness and rank */

fn users_of(pairs: &Value) -> HashMap<String, f64> {
    pairs.as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), pair[1].as_f64().unwrap())).collect()
}

#[test]
fn says_how_near_artists_are_as_the_phone_does() {
    let phone = phone("nearness");
    let built = users_of(&phone["users"]);
    for case in phone["listened"].as_array().unwrap() {
        let users = if case["users"].is_string() { built.clone() } else { users_of(&case["users"]) };
        let near = listened_near(&read::<Vec<_>>(&case["rows"]), &users, popularity(&case["popularity"]));
        let said = case["near"].as_array().unwrap();
        assert_eq!(near.len(), said.len(), "{}", case["name"]);
        for (mine, said) in near.iter().zip(said) {
            assert_eq!((mine.mbid.as_str(), mine.name.as_str()), (said["mbid"].as_str().unwrap(), said["name"].as_str().unwrap()), "{}", case["name"]);
            assert!(close(mine.near, said["near"].as_f64().unwrap()), "{} against {said}", mine.near);
        }
    }
    let filed = filed_near(&read_artists(&phone["related"]["body"]));
    let said = phone["related"]["filed"].as_array().unwrap();
    assert_eq!(filed.len(), said.len());
    for (mine, said) in filed.iter().zip(said) {
        assert_eq!(mine.artist.id, said["artist"]["id"].as_i64().unwrap());
        assert!(close(mine.near, said["near"].as_f64().unwrap()));
    }
    for case in phone["together"].as_array().unwrap() {
        assert!(close(together(case[0].as_f64().unwrap(), case[1].as_f64().unwrap()), case[2].as_f64().unwrap()), "{case}");
    }
    for case in phone["places"].as_array().unwrap() {
        let shared = share_places(&read::<Vec<f64>>(&case[0]), case[1].as_u64().unwrap() as usize);
        assert_eq!(shared, read::<Vec<usize>>(&case[2]), "{case}");
    }
}

#[test]
fn ranks_suggestions_as_the_phone_does() {
    let phone = phone("nearness");
    for case in phone["rank"].as_array().unwrap() {
        let suggested: Vec<Suggested> = read(&case["suggested"]);
        let owned: HashSet<String> = read(&case["owned"]);
        let ranked = rank_suggestions(&suggested, &owned, case["limit"].as_u64().unwrap() as usize);
        let said = case["ranked"].as_array().unwrap();
        assert_eq!(ranked.len(), said.len(), "{case}");
        for (mine, said) in ranked.iter().zip(said) {
            assert_eq!(
                (mine.mbid.as_str(), mine.name.as_str(), mine.because.clone()),
                (said["mbid"].as_str().unwrap(), said["name"].as_str().unwrap(), strings(&said["because"])),
                "{case}"
            );
            assert!(close(mine.score, said["score"].as_f64().unwrap()), "{case}");
        }
    }
    for case in phone["owned"].as_array().unwrap() {
        let artists: Vec<Option<&str>> = case[0].as_array().unwrap().iter().map(Value::as_str).collect();
        let mut owned: Vec<String> = owned_artists(artists).into_iter().collect();
        owned.sort();
        assert_eq!(owned, strings(&case[1]), "{case}");
    }
    for case in phone["weighed"].as_array().unwrap() {
        let totals: Vec<f64> = read(&case[0]);
        let said: Vec<f64> = read(&case[1]);
        let weights = weigh_seeds(&totals, |seconds| *seconds);
        assert!(weights.len() == said.len() && weights.iter().zip(&said).all(|(mine, phones)| close(*mine, *phones)), "{case}");
    }
}

/* policy */

fn same_mix(mine: &TagMix, said: &Value, case: &Value) {
    assert_eq!(mine.tags, strings(&said["tags"]), "{case}");
    let weights = said["weights"].as_array().unwrap();
    assert_eq!(mine.weights.len(), weights.len(), "{case}");
    for pair in weights {
        assert!(close(mine.weights[pair[0].as_str().unwrap()], pair[1].as_f64().unwrap()), "{case}");
    }
    let pairs: Vec<(String, String)> = read(&said["pairs"]);
    assert_eq!(mine.pairs, pairs, "{case}");
}

#[test]
fn reads_settings_tags_and_listening_as_the_phone_does() {
    let phone = phone("policy");
    for case in phone["settings"].as_array().unwrap() {
        let settings = settings_from(&case[0]);
        assert_eq!(serde_json::to_value(&settings).unwrap(), case[1], "{case}");
        assert_eq!(previews_on(&settings), case[2].as_bool().unwrap(), "{case}");
        assert_eq!(settings.popularity(), popularity(&case[3]), "{case}");
        // What was written is what is read back.
        assert_eq!(read::<super::policy::DiscoverSettings>(&case[1]), settings, "{case}");
    }
    for case in phone["popularity"].as_array().unwrap() {
        assert_eq!(popularity_of(&case[0]), popularity(&case[1]), "{case}");
    }
    for case in phone["keys"].as_array().unwrap() {
        assert_eq!(song_key(case[0].as_str().unwrap(), case[1].as_str()), case[2].as_str().unwrap(), "{case}");
    }
    for case in phone["mixes"].as_array().unwrap() {
        let items: Vec<(Vec<String>, f64)> = read(&case[0]);
        same_mix(&tag_mix(&items), &case[1], case);
    }
    for case in phone["fits"].as_array().unwrap() {
        let weights = users_of(&case[1]);
        assert!(close(tag_fit(&strings(&case[0]), &weights), case[2].as_f64().unwrap()), "{case}");
    }
    let now = self::phone("taste")["now"].as_i64().unwrap();
    for case in phone["profiles"].as_array().unwrap() {
        let plays: Vec<Listen> = read(&case["input"]["plays"]);
        let skips: Vec<Skip> = read(&case["input"]["skips"]);
        let tags: HashMap<String, Vec<String>> =
            case["input"]["tags"].as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), strings(&pair[1]))).collect();
        let profile = taste_profile(&plays, &skips, &tags, now);
        let said = case["artists"].as_array().unwrap();
        assert_eq!(profile.artists.len(), said.len(), "{case}");
        for (mine, said) in profile.artists.iter().zip(said) {
            assert_eq!(mine.name, said["name"].as_str().unwrap());
            assert!(close(mine.score, said["score"].as_f64().unwrap()), "{} against {said}", mine.score);
        }
        same_mix(&profile.mix, &case["mix"], case);
    }
    for case in phone["noMatch"].as_array().unwrap() {
        assert_eq!(is_no_match(case[0].as_str()), case[1].as_bool().unwrap(), "{case}");
    }
    for case in phone["wifi"].as_array().unwrap() {
        assert_eq!(is_waiting_wifi(case[0].as_str(), case[1].as_str()), case[2].as_bool().unwrap(), "{case}");
    }
}

#[test]
fn chooses_the_songs_of_a_list_as_the_phone_does() {
    let phone = phone("select");
    let pools: Vec<Vec<Song>> = read(&phone["pools"]);
    for case in phone["selections"].as_array().unwrap() {
        let pool = &pools[case["pool"].as_u64().unwrap() as usize];
        let retained = &pools[case["retained"].as_u64().unwrap() as usize];
        let excluded: HashSet<String> = read(&case["excluded"]);
        let edition = Some(case["edition"].clone()).filter(|edition| !edition.is_null());
        let chosen = select_songs(pool, retained, case["count"].as_u64().unwrap() as usize, &excluded, &Selection { edition });
        let ids: Vec<&str> = chosen.iter().map(|song| song.recording_mbid.as_str()).collect();
        assert_eq!(ids, case["chosen"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect::<Vec<_>>(), "{}", case["name"]);
    }
}

#[test]
fn a_song_is_written_back_as_it_was_read() {
    let phone = phone("select");
    for song in phone["pools"].as_array().unwrap().iter().flat_map(|pool| pool.as_array().unwrap()) {
        let mut written = serde_json::to_value(read::<Song>(song)).unwrap();
        // A song of the phone's tests lacks what every song the phone keeps has.
        for kept in ["because", "release", "coverUrl"] {
            if song.get(kept).is_none() {
                written.as_object_mut().unwrap().remove(kept);
            }
        }
        assert_eq!(&written, song);
    }
    let kept = json!({
        "recordingMbid": "r", "title": "T", "artist": "A", "artistMbid": "a", "release": null, "coverUrl": "https://x", "because": "B · C",
        "familiar": false, "score": 1.5, "tags": ["pop"], "durationSec": null, "edition": 1_733_400_000_000_u64, "share": 1,
        "why": { "kind": "near", "seeds": ["B"], "searched": [], "tags": ["pop"], "similarity": null, "fresh": true, "witness": "both", "later": 1 },
        "listens": 20, "somethingNew": { "kept": [1, 2] },
    });
    assert_eq!(serde_json::to_value(read::<Song>(&kept)).unwrap(), kept);
}

/* why */

#[test]
fn says_why_a_song_is_on_the_list_in_every_language_as_the_phone_does() {
    let phone = phone("why");
    let whys: Vec<Why> = read(&phone["whys"]);
    let near: Vec<Option<f64>> = read(&phone["near"]);
    for (language, said) in phone["said"].as_object().unwrap() {
        let place = crate::words::place_of(language).unwrap_or_else(|| panic!("{language} is spoken"));
        let words = words_in(place);
        for (why, line) in whys.iter().zip(said["explain"].as_array().unwrap()) {
            assert_eq!(explain_in(why, &words), line.as_str().unwrap(), "{language}");
        }
        for (entry, line) in phone["entries"].as_array().unwrap().iter().zip(said["entries"].as_array().unwrap()) {
            let why: Option<Why> = entry.get("why").map(read);
            let made = explain_entry_in(why.as_ref(), entry["because"].as_str().unwrap(), entry["familiar"].as_bool().unwrap(), &words);
            assert_eq!(made, line.as_str().unwrap(), "{language}");
        }
        for (similarity, word) in near.iter().zip(said["near"].as_array().unwrap()) {
            assert_eq!(nearness_word_in(*similarity, &words).as_deref(), word.as_str(), "{language}");
        }
    }
}

/* verify and video */

/// A track of the library as the phone's test writes one.
struct Shelved {
    id: String,
    title: String,
    artist: Option<String>,
}

impl Labelled for Shelved {
    fn id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn artist(&self) -> Option<&str> {
        self.artist.as_deref()
    }
}

#[test]
fn finds_downloads_that_are_another_song_as_the_phone_does() {
    let phone = phone("verify");
    let jobs: Vec<Value> = phone["jobs"].as_array().unwrap().iter().map(|case| case["job"].clone()).collect();
    for case in phone["jobs"].as_array().unwrap() {
        let video = &case["job"]["video"];
        let place = placement_of(video).map(|place| {
            let mut written = json!({
                "album": place.album, "title": place.title, "artist": place.artist, "track": place.track, "disc": place.disc,
                "year": place.year, "genre": place.genre,
            });
            if let Some(album_artist) = place.album_artist {
                written["albumArtist"] = json!(album_artist);
            }
            written
        });
        assert_eq!(place.unwrap_or(Value::Null), case["placement"], "{case}");
        let tagged = tagged_as(video).map(|label| json!({ "title": label.title, "artist": label.artist }));
        assert_eq!(tagged.unwrap_or(Value::Null), case["tagged"], "{case}");
        assert_eq!(is_suspect(&case["job"]), case["suspect"].as_bool().unwrap(), "{case}");
        assert_eq!(found_another(&case["job"]), case["foundAnother"].as_bool().unwrap(), "{case}");
    }
    let wrong: Vec<i64> = wrong_finds(&jobs).into_iter().map(|job| place_in(&jobs, job)).collect();
    assert_eq!(wrong, read::<Vec<i64>>(&phone["wrongFinds"]));

    let tracks: Vec<Shelved> = phone["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| Shelved {
            id: track["id"].as_str().unwrap().into(),
            title: track["title"].as_str().unwrap().into(),
            artist: track["artist"].as_str().map(str::to_string),
        })
        .collect();
    for case in phone["mistakes"].as_array().unwrap() {
        let jobs: Vec<Value> = read(&case["jobs"]);
        let right: HashSet<String> = read(&case["right"]);
        let found: Vec<(String, String)> = library_mistakes(&jobs, &tracks, &right)
            .into_iter()
            .map(|one| (one.track.id.clone(), one.job["id"].as_str().unwrap().to_string()))
            .collect();
        assert_eq!(found, read::<Vec<(String, String)>>(&case["found"]), "{case}");
    }
    for case in phone["names"].as_array().unwrap() {
        assert_eq!(names_song(case[0].as_str().unwrap(), case[1].as_str().unwrap()), case[2].as_bool().unwrap(), "{case}");
    }
    for case in phone["another"].as_array().unwrap() {
        assert_eq!(names_another(case[0].as_str().unwrap(), case[1].as_str(), case[2].as_str().unwrap()), case[3].as_bool().unwrap(), "{case}");
    }
    for case in phone["videoNames"].as_array().unwrap() {
        let named = name_of_video(case[0].as_str().unwrap(), case[1].as_str().unwrap(), case[2].as_str());
        assert_eq!(json!({ "title": named.title, "artist": named.artist }), case[3], "{case}");
    }
    assert_eq!(right_key("42", "abc"), phone["rightKey"].as_str().unwrap());
}

#[test]
fn chooses_the_video_that_is_the_song_as_the_phone_does() {
    let phone = phone("verify");
    for case in phone["writings"].as_array().unwrap() {
        let [song, video, artist] = [0, 1, 2].map(|at| case[at].as_str().unwrap());
        assert_eq!(in_other_writing(song, video, artist), case[3].as_bool().unwrap(), "{case}");
    }
    for case in phone["choices"].as_array().unwrap() {
        let song = &case["song"];
        let wanted = Wanted {
            title: song["title"].as_str().unwrap(),
            artist: song["artist"].as_str().unwrap(),
            duration_sec: song["durationSec"].as_f64(),
            loose: song["loose"].as_bool().unwrap_or(false),
        };
        let videos = case["videos"].as_array().unwrap();
        let chosen = choose_video(&wanted, videos).map_or(-1, |video| place_in(videos, video));
        assert_eq!(chosen, case["chosen"].as_i64().unwrap(), "{case}");
    }
    for case in phone["queries"].as_array().unwrap() {
        assert_eq!(find_query(case[0].as_str().unwrap(), case[1].as_str().unwrap()), case[2].as_str().unwrap(), "{case}");
    }
}

/* songs, deezer and preview */

/// Numbers as numbers, whichever way they were written: `200` and `200.0` are one length.
fn numbers_as_numbers(mut value: Value, fields: &[&str]) -> Value {
    for field in fields {
        value[*field] = value[*field].as_f64().map_or(Value::Null, |n| json!(n));
    }
    value
}

fn same_offers(mine: &[Offer], said: &Value, case: &str) {
    let said = said.as_array().unwrap();
    assert_eq!(mine.len(), said.len(), "{case}");
    for (offer, said) in mine.iter().zip(said) {
        let written = numbers_as_numbers(serde_json::to_value(offer).unwrap(), &["durationSec", "listens", "weight"]);
        let phones = numbers_as_numbers(said.clone(), &["durationSec", "listens", "weight"]);
        assert!(close(offer.weight, said["weight"].as_f64().unwrap()), "{case}");
        let unweighed = |mut value: Value| {
            value.as_object_mut().unwrap().remove("weight");
            value
        };
        assert_eq!(unweighed(written), unweighed(phones), "{case}");
    }
}

fn same_placed<T: PartialEq + std::fmt::Debug>(mine: &[Placed<T>], said: &Value, song: impl Fn(&Value) -> T, case: &str) {
    let said = said.as_array().unwrap();
    assert_eq!(mine.len(), said.len(), "{case}");
    for (placed, said) in mine.iter().zip(said) {
        assert_eq!((&placed.song, placed.place as u64), (&song(&said["song"]), said["place"].as_u64().unwrap()), "{case}");
        assert!(close(placed.weight, said["weight"].as_f64().unwrap()), "{case}");
    }
}

#[test]
fn chooses_an_artists_songs_as_the_phone_does() {
    let phone = phone("songs");
    for case in phone["shopTakes"].as_array().unwrap() {
        assert_eq!(shop_take(&read::<DeezerTrack>(&case[0])).as_deref(), case[1].as_str(), "{case}");
    }
    let hers: Vec<DeezerTrack> = read(&phone["hers"]);
    let twice: Vec<DeezerTrack> = hers.iter().chain(&hers).cloned().collect();
    let eight: Vec<DeezerTrack> = read(&phone["eight"]);
    let list = |name: &Value| match name.as_str().unwrap() {
        "hers" => &hers,
        "eight" => &eight,
        _ => &twice,
    };
    let aurora = DeezerArtist { id: 7_699_874, name: "AURORA".into(), fans: Some(560_226.) };
    for case in phone["shopSongs"].as_array().unwrap() {
        let tracks = list(&case["tracks"]);
        let owned: HashSet<String> = read(&case["owned"]);
        let songs: Vec<i64> = shop_songs(tracks, &aurora, &owned).into_iter().map(|song| place_in(tracks, song)).collect();
        assert_eq!(songs, read::<Vec<i64>>(&case["songs"]), "{case}");
    }
    let ten: Vec<String> = (1..=12).map(|n| format!("song {n}")).collect();
    let lists: [Vec<String>; 4] = [ten.clone(), vec!["a".into(), "b".into()], Vec::new(), ten[..4].to_vec()];
    for case in phone["stretches"].as_array().unwrap() {
        let (pick, megastar) = (popularity(&case["popularity"]), case["megastar"].as_bool().unwrap());
        assert_eq!(first_stretch(pick, megastar), read::<(usize, usize)>(&case["stretch"]), "{case}");
        for (songs, said) in lists.iter().zip(case["first"].as_array().unwrap()) {
            same_placed(&first_songs(songs, pick, megastar), said, |song| song.as_str().unwrap().to_string(), &case.to_string());
        }
    }
    let places: Vec<u64> = (0..30).collect();
    for case in phone["more"].as_array().unwrap() {
        same_placed(&more_songs(&places, popularity(&case[0])), &case[1], |song| song.as_u64().unwrap(), &case[0].to_string());
    }
    for case in phone["offers"].as_array().unwrap() {
        let artist: DeezerArtist = read(&case["artist"]);
        let owned: HashSet<String> = read(&case["owned"]);
        let offers = shop_offers(list(&case["tracks"]), &artist, &owned, case["familiar"].as_bool().unwrap(), popularity(&case["popularity"]));
        same_offers(&offers, &case["offers"], &case["artist"].to_string());
    }
    for case in phone["shopIds"].as_array().unwrap() {
        assert_eq!(shop_song_id(case[0].as_f64().unwrap().trunc() as i64), case[1].as_str().unwrap(), "{case}");
    }
    for case in phone["isShop"].as_array().unwrap() {
        assert_eq!(is_shop_song(case[0].as_str().unwrap()), case[1].as_bool().unwrap(), "{case}");
    }
    for case in phone["issued"].as_array().unwrap() {
        assert_eq!(read_issued(&case[0]), read::<HashMap<String, Issued>>(&case[1]), "{case}");
    }
    for case in phone["takes"].as_array().unwrap() {
        let issued: Option<Issued> = read(&case[1]);
        assert_eq!(recording_take(&read::<Recording>(&case[0]), "artist-1", issued.as_ref()).as_deref(), case[2].as_str(), "{case}");
    }
    let details: HashMap<String, Recording> =
        phone["details"].as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), read(&pair[1]))).collect();
    let issued: HashMap<String, Issued> = read(&phone["issuedBuilt"]);
    let mbid = phone["artistMbid"].as_str().unwrap();
    for case in phone["listened"].as_array().unwrap() {
        let rows: Vec<Played> = read(&case["rows"]);
        let owned: HashSet<String> = read(&case["owned"]);
        let offers = listened_offers(
            &rows,
            &details,
            &issued,
            mbid,
            "AURORA",
            &owned,
            case["familiar"].as_bool().unwrap(),
            popularity(&case["popularity"]),
            |recording| recording.caa_id.filter(|id| *id != 0).map(|id| format!("cover:{id}")),
        );
        same_offers(&offers, &case["offers"], &format!("{} {}", case["familiar"], case["popularity"]));
    }
    for case in phone["artistNames"].as_array().unwrap() {
        assert_eq!(artist_name(case[0].as_str().unwrap()), case[1].as_str().unwrap());
    }
}

#[test]
fn reads_deezer_and_picks_a_preview_as_the_phone_does() {
    let phone = phone("songs");
    for case in phone["artists"].as_array().unwrap() {
        let said = case[1].as_array().unwrap();
        let artists = read_artists(&case[0]);
        assert_eq!(artists.len(), said.len(), "{case}");
        for (artist, said) in artists.iter().zip(said) {
            assert_eq!((artist.id, artist.name.as_str(), artist.fans), (said["id"].as_i64().unwrap(), said["name"].as_str().unwrap(), said["fans"].as_f64()), "{case}");
        }
    }
    for case in phone["tracks"].as_array().unwrap() {
        assert_eq!(read_tracks(&case[0]), read::<Vec<DeezerTrack>>(&case[1]), "{case}");
    }
    for case in phone["shopTrackOf"].as_array().unwrap() {
        assert_eq!(shop_track_of(case[0].as_str().unwrap()), case[1].as_i64(), "{case}");
    }
    for case in phone["previewQueries"].as_array().unwrap() {
        assert_eq!(preview_query(case[0].as_str().unwrap(), case[1].as_str().unwrap()), case[2].as_str().unwrap(), "{case}");
    }
    for case in phone["picks"].as_array().unwrap() {
        let tracks: Vec<DeezerTrack> = read(&case["tracks"]);
        let song = &case["song"];
        let picked = pick_preview(song["artist"].as_str().unwrap(), song["title"].as_str().unwrap(), song["durationSec"].as_f64(), &tracks)
            .map_or(-1, |track| place_in(&tracks, track));
        assert_eq!(picked, case["picked"].as_i64().unwrap(), "{case}");
    }
    for case in phone["addresses"].as_array().unwrap() {
        assert_eq!(is_preview_address(case[0].as_str()), case[1].as_bool().unwrap(), "{case}");
    }
}

//! Where Discover's songs come from, held to the phone: its readings of what ListenBrainz really
//! answered, what its client asked for each question and waited between refusals, and how it
//! settled names and with what requests (data/discover/sources.json, from
//! scripts/discover/sources.mjs).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::discover::identity::{
    By, IdentityStore, KeptSong, NAMESAKES_LOOKED_AT, Proof, TITLES_ASKED, Titled, artist_by_recordings, artist_by_songs, evidence,
    identify, identity_key, lone_namesake, namesakes, namesakes_path, recordings_path, telling, titles_by_artist,
};
use crate::discover::listenbrainz::{
    ArtistFacts, Band, Host, ListenBrainz, Nearness, Operator, RadioArtist, RadioSize, Recording, TaggedRecording, cover_url,
    read_details, read_facts, read_nearness, read_popularity, read_radio, read_tag_radio,
};
use crate::web::{Failed, Failure};

pub(crate) fn read(name: &str) -> Value {
    let path = format!("{}/data/discover/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{path}"))).unwrap()
}

static DATA: LazyLock<Value> = LazyLock::new(|| read("sources.json"));

/// Whether two values are the same as JSON says them: a number the same number however it was
/// written (the phone's 1543 is the desktop's 1543.0) and however serde_json read its digits.
pub(crate) fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            let (left, right) = (left.as_f64().unwrap(), right.as_f64().unwrap());
            // serde_json reads a number's digits to within one unit in the last place, not always
            // to the nearest (without its float_roundtrip, which the crate does not turn on): the
            // phone's 0.4429860541427399 comes back as its neighbour.
            left == right || (left.to_bits() as i64 - right.to_bits() as i64).abs() <= 1
        }
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len() && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
        }
        _ => left == right,
    }
}

#[track_caller]
pub(crate) fn assert_same(desktop: &Value, phone: &Value, what: &str) {
    assert!(same(desktop, phone), "{what}\n desktop {desktop}\n   phone {phone}");
}

pub(crate) fn recording_json(recording: &Recording) -> Value {
    let mut value = json!({
        "mbid": recording.mbid, "title": recording.title, "artist": recording.artist, "release": recording.release,
        "caaId": recording.caa_id, "caaReleaseMbid": recording.caa_release_mbid, "durationSec": recording.duration_sec,
        "tags": recording.tags,
    });
    if let Some(artists) = &recording.artists {
        value["artists"] = artists.iter().map(|one| json!({ "mbid": one.mbid, "name": one.name })).collect();
    }
    value
}

/// A recording as the phone wrote one, read back.
fn recording_of(value: &Value) -> Recording {
    let text = |key: &str| value[key].as_str().map(String::from);
    Recording {
        mbid: text("mbid").unwrap(),
        title: text("title").unwrap(),
        artist: text("artist").unwrap(),
        release: text("release"),
        caa_id: value["caaId"].as_i64(),
        caa_release_mbid: text("caaReleaseMbid"),
        duration_sec: value["durationSec"].as_f64(),
        tags: value["tags"].as_array().unwrap().iter().map(|tag| tag.as_str().unwrap().to_string()).collect(),
        artists: value["artists"].as_array().map(|all| {
            all.iter()
                .map(|one| crate::discover::listenbrainz::Credited {
                    mbid: one["mbid"].as_str().unwrap().into(),
                    name: one["name"].as_str().unwrap().into(),
                })
                .collect()
        }),
    }
}

fn keyed<T>(map: &HashMap<String, T>, each: impl Fn(&T) -> Value) -> Value {
    Value::Object(map.iter().map(|(key, value)| (key.clone(), each(value))).collect())
}

fn nearness_json(near: &Nearness) -> Value {
    json!({ "name": near.name, "similarity": near.similarity })
}

fn radio_json(artists: &[RadioArtist]) -> Value {
    // Sorted by id, as the desktop reads the answer's keys (read_radio).
    let mut artists: Vec<&RadioArtist> = artists.iter().collect();
    artists.sort_by(|left, right| left.mbid.cmp(&right.mbid));
    artists
        .iter()
        .map(|artist| {
            let recordings: Vec<Value> =
                artist.recordings.iter().map(|one| json!({ "mbid": one.mbid, "listens": one.listens })).collect();
            json!({ "mbid": artist.mbid, "name": artist.name, "recordings": recordings })
        })
        .collect()
}

fn phone_radio(value: &Value) -> Value {
    let mut artists = value.as_array().unwrap().clone();
    artists.sort_by(|left, right| left["mbid"].as_str().cmp(&right["mbid"].as_str()));
    Value::Array(artists)
}

fn tagged_json(rows: &[TaggedRecording]) -> Value {
    rows.iter().map(|row| json!({ "mbid": row.mbid, "percent": row.percent })).collect()
}

fn facts_json(facts: &ArtistFacts) -> Value {
    json!({ "deezerId": facts.deezer_id, "tags": facts.tags })
}

fn pairs(name: &str) -> &'static [Value] {
    DATA["readers"][name].as_array().unwrap()
}

#[test]
fn reads_listenbrainz_answers_as_the_phone_does() {
    for pair in pairs("nearness") {
        assert_same(&keyed(&read_nearness(&pair[0]), nearness_json), &pair[1], &format!("nearness of {}", pair[0]));
    }
    for pair in pairs("radio") {
        assert_same(&radio_json(&read_radio(&pair[0])), &phone_radio(&pair[1]), &format!("radio of {}", pair[0]));
    }
    for pair in pairs("tagged") {
        assert_same(&tagged_json(&read_tag_radio(&pair[0])), &pair[1], &format!("tag radio of {}", pair[0]));
    }
    for pair in pairs("details") {
        assert_same(&keyed(&read_details(&pair[0]), recording_json), &pair[1], &format!("details of {}", pair[0]));
    }
    for pair in pairs("popularity") {
        assert_same(&keyed(&read_popularity(&pair[0]), |users| json!(users)), &pair[1], &format!("popularity of {}", pair[0]));
    }
    for pair in pairs("facts") {
        assert_same(&keyed(&read_facts(&pair[0]), facts_json), &pair[1], &format!("facts of {}", pair[0]));
    }
    for pair in pairs("covers") {
        assert_eq!(json!(cover_url(&recording_of(&pair[0]))), pair[1], "{}", pair[0]);
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|one| one.as_str().unwrap().to_string()).collect()
}

fn band(value: &Value) -> Band {
    Band { begin: value["begin"].as_u64().unwrap() as u32, end: value["end"].as_u64().unwrap() as u32 }
}

/// The client, answered by each case's table of answers in turn as the phone's fetch was: what it
/// asked, where and with what, what it waited between refusals, and what came of it.
#[test]
fn asks_listenbrainz_as_the_phone_does() {
    for case in DATA["clients"].as_array().unwrap() {
        let call = case["call"].as_str().unwrap();
        let given = case["answers"].as_array().unwrap().clone();
        let asked = Mutex::new(Vec::new());
        let waits = Mutex::new(Vec::new());
        let client = ListenBrainz::answered_by(
            |host: Host, path: &str, body: Option<&Value>| {
                let mut asked = asked.lock().unwrap();
                let method = if body.is_some() { "POST" } else { "GET" };
                asked.push(json!({ "url": format!("{}{path}", host.address()), "method": method, "body": body.cloned() }));
                let answer = &given[(asked.len() - 1).min(given.len() - 1)];
                let status = answer["status"].as_u64().unwrap_or(200) as u16;
                if status >= 400 {
                    let headers: Vec<(&str, &str)> = answer["headers"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
                        .collect();
                    return Err(Failed::refused(status, &headers));
                }
                Ok(answer["body"].clone())
            },
            |how_long: Duration| {
                waits.lock().unwrap().push(how_long.as_secs_f64() * 1_000.);
                Ok::<(), Failure>(())
            },
        );
        let args = &case["args"];
        let made: Result<Value, Failed> = match call {
            "similarArtists" => client
                .similar_artists(args[0].as_str().unwrap())
                .map(|rows| rows.iter().map(|row| json!({ "mbid": row.mbid, "name": row.name, "score": row.score })).collect()),
            "nearnessTo" => client.nearness_to(&strings(&args[0])).map(|near| keyed(&near, nearness_json)),
            "artistRadio" => {
                let size = RadioSize {
                    artists: args[2]["artists"].as_u64().unwrap() as u32,
                    recordings: args[2]["recordings"].as_u64().unwrap() as u32,
                };
                client.artist_radio(args[0].as_str().unwrap(), band(&args[1]), size).map(|artists| radio_json(&artists))
            }
            "tagRadio" => {
                let operator = if args[1] == "and" { Operator::And } else { Operator::Or };
                let count = args[3].as_u64().unwrap() as usize;
                client.tag_radio(&strings(&args[0]), operator, band(&args[2]), count).map(|rows| tagged_json(&rows))
            }
            "recordingDetails" => client.recording_details(&strings(&args[0])).map(|found| keyed(&found, recording_json)),
            "topRecordings" => client
                .top_recordings(args[0].as_str().unwrap(), args[1].as_u64().unwrap() as usize)
                .map(|found| found.iter().map(recording_json).collect()),
            "artistPopularity" => client.artist_popularity(&strings(&args[0])).map(|users| keyed(&users, |count| json!(count))),
            "artistFacts" => client.artist_facts(&strings(&args[0])).map(|facts| keyed(&facts, facts_json)),
            other => panic!("no such call {other}"),
        };
        let what = format!("{call} {}", args.to_string().chars().take(80).collect::<String>());
        assert_same(&Value::Array(asked.lock().unwrap().clone()), &case["asked"], &format!("{what}: asked"));
        assert_same(&json!(waits.lock().unwrap().clone()), &case["waits"], &format!("{what}: waited"));
        match made {
            Ok(result) => {
                let phone = if call == "artistRadio" { phone_radio(&case["result"]) } else { case["result"].clone() };
                assert_same(&result, &phone, &format!("{what}: result"));
            }
            Err(failed) => assert_eq!(json!(failed.status_of()), case["failed"], "{what}: failed"),
        }
    }
}

fn proof_of(value: &Value) -> Vec<Proof> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|one| Proof { title: one["title"].as_str().unwrap().into(), loose: one["loose"].as_str().unwrap_or("").into() })
        .collect()
}

fn proof_json(proof: &[Proof]) -> Value {
    proof.iter().map(|one| json!({ "title": one.title, "loose": one.loose })).collect()
}

#[test]
fn tells_titles_apart_as_the_phone_does() {
    let identity = &DATA["identity"];
    assert_eq!(identity["titlesAsked"], json!(TITLES_ASKED));
    for case in identity["telling"].as_array().unwrap() {
        assert_eq!(json!(telling(case[0].as_str().unwrap(), case[1].as_str())), case[2], "{case}");
    }
    for case in identity["evidence"].as_array().unwrap() {
        let most = match &case[2] {
            Value::Null => TITLES_ASKED,
            Value::String(_) => usize::MAX,
            number => number.as_u64().unwrap() as usize,
        };
        assert_same(&proof_json(&evidence(&strings(&case[0]), case[1].as_str().unwrap(), most)), &case[3], &case.to_string());
    }
    for case in identity["titles"].as_array().unwrap() {
        let tracks: Vec<Titled> = case[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| Titled { id: one["id"].as_str().unwrap(), title: one["title"].as_str().unwrap(), artist: one["artist"].as_str() })
            .collect();
        let played: HashMap<String, f64> =
            case[1].as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().to_string(), pair[1].as_f64().unwrap())).collect();
        let kept: Vec<KeptSong> = case[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| KeptSong { title: one["title"].as_str().unwrap(), artist: one["artist"].as_str().unwrap() })
            .collect();
        assert_same(&keyed(&titles_by_artist(&tracks, &played, &kept), |titles| json!(titles)), &case[3], &case.to_string());
    }
}

#[test]
fn asks_musicbrainz_about_names_as_the_phone_does() {
    let identity = &DATA["identity"];
    for case in identity["paths"].as_array().unwrap() {
        assert_eq!(json!(recordings_path(case[0].as_str().unwrap(), &proof_of(&case[1]))), case[2], "{case}");
    }
    for case in identity["namesakesPaths"].as_array().unwrap() {
        assert_eq!(json!(namesakes_path(case[0].as_str().unwrap())), case[1], "{case}");
    }
    for case in identity["byRecordings"].as_array().unwrap() {
        let name = case[1].as_str().unwrap();
        assert_eq!(json!(artist_by_recordings(&case[0], name, &proof_of(&case[2]))), case[3], "{name} {}", case[2]);
    }
    for case in identity["lone"].as_array().unwrap() {
        assert_eq!(json!(lone_namesake(&case[0], case[1].as_str().unwrap())), case[2], "{}", case[1]);
    }
    for case in identity["keys"].as_array().unwrap() {
        let how = if case[0] == "songs" { By::Songs } else { By::Name };
        assert_eq!(json!(identity_key(how, case[1].as_str().unwrap())), case[2]);
    }
}

/// The phone's table of names: its rows in the order first written, as its Map keeps them.
struct Table(Vec<(String, Option<String>)>);

impl IdentityStore for Table {
    fn get(&self, how: By, name: &str) -> Option<Option<String>> {
        let key = identity_key(how, name);
        self.0.iter().find(|(had, _)| *had == key).map(|(_, id)| id.clone())
    }

    fn put(&mut self, how: By, name: &str, id: Option<&str>) {
        let key = identity_key(how, name);
        match self.0.iter_mut().find(|(had, _)| *had == key) {
            Some(row) => row.1 = id.map(String::from),
            None => self.0.push((key, id.map(String::from))),
        }
    }
}

#[test]
fn settles_names_as_the_phone_does() {
    for case in DATA["identity"]["settle"].as_array().unwrap() {
        let start = case["start"].as_object().unwrap();
        let mut table = Table(start.iter().map(|(key, id)| (key.clone(), id.as_str().map(String::from))).collect());
        let mut sessions: Vec<HashMap<String, Option<String>>> = Vec::new();
        for step in case["steps"].as_array().unwrap() {
            let name = step["name"].as_str().unwrap();
            let run = step["run"].as_u64().unwrap() as usize;
            while sessions.len() <= run {
                sessions.push(HashMap::new());
            }
            let mut asked = Vec::new();
            let mut ask = |path: &str| {
                asked.push(path.to_string());
                Ok::<Value, Failure>(if path.starts_with("/recording/") { case["recordings"].clone() } else { case["artists"].clone() })
            };
            let settled = identify(name, &strings(&step["titles"]), &mut ask, &mut table, &mut sessions[run]).unwrap();
            let by = settled.by.map(By::word);
            assert_eq!(json!({ "id": settled.id, "by": by }), step["settled"], "{name} {}", step["titles"]);
            assert_eq!(json!(asked), step["asked"], "{name} {}", step["titles"]);
        }
        let kept: Vec<Value> = table.0.iter().map(|(key, id)| json!([key, id])).collect();
        assert_eq!(Value::Array(kept), case["kept"]);
    }
}

/// ListenBrainz itself, once, for an artist it is sure to know: asks over the network, so only
/// with `--ignored`.
#[test]
#[ignore]
fn asks_listenbrainz_itself() {
    let client = ListenBrainz::on_the_network(&|| false);
    let near = client.nearness_to(&["484a4e90-6899-4e4b-a948-a2255d365340".to_string()]).unwrap();
    assert!(near.values().any(|one| one.similarity == 1.));
}

#[test]
fn tells_deezers_namesakes_apart_as_the_phone_does() {
    use crate::discover::deezer::{DeezerArtist, DeezerTrack};
    let deezer = &DATA["identity"]["deezer"];
    assert_eq!(deezer["lookedAt"], json!(NAMESAKES_LOOKED_AT));
    for case in deezer["namesakes"].as_array().unwrap() {
        let among: Vec<DeezerArtist> = serde_json::from_value(case[1].clone()).unwrap();
        let name = case[0].as_str().unwrap();
        assert_same(&serde_json::to_value(namesakes(&among, name)).unwrap(), &case[2], name);
    }
    for case in deezer["bySongs"].as_array().unwrap() {
        let candidates: Vec<(DeezerArtist, Vec<DeezerTrack>)> = case[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| (serde_json::from_value(one["artist"].clone()).unwrap(), serde_json::from_value(one["tracks"].clone()).unwrap()))
            .collect();
        let chosen = artist_by_songs(&candidates, &proof_of(&case[1]));
        assert_eq!(json!(chosen.map(|artist| artist.id)), case[2], "{}", case[1]);
    }
}

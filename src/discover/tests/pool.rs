//! Gathering the pool, held to the phone: each of its builds answered with what the three
//! services gave on the day as its tests bend them, every question it put logged with the answer
//! it got (data/discover/pool.json, from scripts/discover/sources.mjs). The desktop's build is
//! answered from that log, must ask what the phone asked and nothing else, and must make the
//! same pool of it, song for song and score for score, with the same report and steps, or come to
//! the same fault.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::sources_tests::{assert_same, read, same};
use crate::discover::deezer::{DeezerArtist, DeezerTrack};
use crate::discover::listenbrainz::{ArtistFacts, Band, Operator, RadioArtist, RadioSize, Recording, TaggedRecording};
use crate::discover::pool::{
    AnswerCache, BuildFault, Closing, Hooks, Kept, PoolInput, Remembering, SideBySide, Sources, Step, TagSearch, Unbuilt, band_of,
    gather_pool, memory_cache, popularity_tilt, same_artist, Answer,
};
use crate::discover::policy::Popularity;
use crate::discover::rank::Candidate;
use crate::discover::songs::Issued;
use crate::discover::taste::{Feedback, Seed, standings};
use crate::web::{Failed, Failure};

static DATA: LazyLock<Value> = LazyLock::new(|| read("pool.json"));

/// A question the phone put, and the answer it got: in the list of answers by its place, or how
/// it failed.
struct Logged {
    kind: String,
    args: Value,
    answer: Result<Value, Value>,
}

/// The three services as the phone's build heard them: each question answered as the phone's was
/// at the same question, the first of them not yet given; what the phone was never asked is
/// written down, and answered as nobody being there.
struct Recorded {
    log: Vec<Logged>,
    given: Mutex<Vec<bool>>,
    /// The ids answered so far of the questions asked in batches, by kind.
    covered: Mutex<std::collections::HashSet<(String, String)>>,
    strange: Mutex<Vec<String>>,
    stopped: AtomicBool,
}

impl Recorded {
    fn of(log: &Value) -> Recorded {
        let values = DATA["values"].as_array().unwrap();
        let log: Vec<Logged> = log
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| Logged {
                kind: entry["kind"].as_str().unwrap().to_string(),
                args: entry["args"].clone(),
                answer: match entry.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(values[entry["value"].as_u64().unwrap() as usize].clone()),
                },
            })
            .collect();
        let given = Mutex::new(vec![false; log.len()]);
        Recorded { log, given, covered: Mutex::new(Default::default()), strange: Mutex::new(Vec::new()), stopped: AtomicBool::new(false) }
    }

    fn answer<T: DeserializeOwned>(&self, kind: &str, args: Value) -> Result<T, Failed> {
        let found = {
            let mut given = self.given.lock().unwrap();
            let at = (0..self.log.len()).find(|at| !given[*at] && self.log[*at].kind == kind && same(&self.log[*at].args, &args));
            if let Some(at) = at {
                given[at] = true;
            }
            at
        };
        let Some(at) = found else {
            self.strange.lock().unwrap().push(format!("{kind} {args}"));
            return Err(Failure::Unreachable.into());
        };
        match &self.log[at].answer {
            Ok(value) => Ok(serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{kind}: {error}"))),
            Err(error) => Err(self.failed(error)),
        }
    }

    /// A recorded failure as the desktop's requests fail.
    fn failed(&self, error: &Value) -> Failed {
        if error["abort"] == true {
            self.stopped.store(true, Ordering::SeqCst);
            return Failure::Stopped.into();
        }
        if error["network"] == true {
            let mut failed = Failed::from(Failure::Unreachable);
            failed.slow = error["slow"] == true;
            return failed;
        }
        Failed::refused(error["status"].as_u64().unwrap() as u16, &[])
    }

    /// The answer to a question asked by ids in batches (a recording's details, its issues). The
    /// ids stand in the order the phone's promises for the artists they came from happened to
    /// settle in, which is JavaScript's scheduling and no rule of the pool's; where there are
    /// more than one batch holds, another order is other batches. So each id is answered from
    /// whichever batch the phone asked it in, and a batch counts as asked once every id of it has
    /// been.
    fn by_ids<T: DeserializeOwned>(&self, kind: &str, ids: &[String]) -> Result<T, Failed> {
        let mut merged = serde_json::Map::new();
        let mut given = self.given.lock().unwrap();
        let mut covered = self.covered.lock().unwrap();
        for id in ids {
            let holder = (0..self.log.len()).find(|at| {
                self.log[*at].kind == kind
                    && self.log[*at].args[0].as_array().is_some_and(|asked| asked.iter().any(|one| one.as_str() == Some(id)))
                    && !covered.contains(&(kind.to_string(), format!("{at} {id}")))
            });
            let Some(at) = holder else {
                self.strange.lock().unwrap().push(format!("{kind} {id}"));
                return Err(Failure::Unreachable.into());
            };
            covered.insert((kind.to_string(), format!("{at} {id}")));
            match &self.log[at].answer {
                Ok(value) => {
                    if let Some(found) = value.get(id) {
                        merged.insert(id.clone(), found.clone());
                    }
                }
                Err(error) => {
                    given[at] = true;
                    return Err(self.failed(error));
                }
            }
            let all = self.log[at].args[0].as_array().unwrap();
            if all.iter().all(|one| covered.contains(&(kind.to_string(), format!("{at} {}", one.as_str().unwrap_or(""))))) {
                given[at] = true;
            }
        }
        Ok(serde_json::from_value(Value::Object(merged)).unwrap_or_else(|error| panic!("{kind}: {error}")))
    }

    /// What the phone was asked and the desktop was not, and what the desktop asked and the
    /// phone was not.
    fn unlike(&self) -> (Vec<String>, Vec<String>) {
        let given = self.given.lock().unwrap();
        let left = self.log.iter().zip(given.iter()).filter(|(_, given)| !**given).map(|(one, _)| format!("{} {}", one.kind, one.args)).collect();
        (left, self.strange.lock().unwrap().clone())
    }
}

fn band_json(band: Band) -> Value {
    json!({ "begin": band.begin, "end": band.end })
}

impl Sources for Recorded {
    fn resolve(&self, name: &str, titles: &[String]) -> Result<Option<String>, Failed> {
        self.answer("resolve", json!([name, titles]))
    }
    fn similar(&self, mbid: &str) -> Result<Vec<Candidate>, Failed> {
        self.answer("similar", json!([mbid]))
    }
    fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
        self.answer("popularity", json!([mbids]))
    }
    fn facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
        self.answer("facts", json!([mbids]))
    }
    fn find(&self, name: &str) -> Result<Vec<DeezerArtist>, Failed> {
        self.answer("find", json!([name]))
    }
    fn related(&self, id: i64) -> Result<Vec<DeezerArtist>, Failed> {
        self.answer("related", json!([id]))
    }
    fn top(&self, id: i64, limit: usize) -> Result<Vec<DeezerTrack>, Failed> {
        self.answer("top", json!([id, limit]))
    }
    fn radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
        self.answer("radio", json!([mbid, band_json(band), { "artists": size.artists, "recordings": size.recordings }]))
    }
    fn details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed> {
        self.by_ids("details", mbids)
    }
    fn issued(&self, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed> {
        self.by_ids("issued", mbids)
    }
    fn tagged(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed> {
        self.answer("tagged", json!([tags, operator.word(), band_json(band), count]))
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|one| one.as_str().unwrap().to_string()).collect()
}

/// The phone's input as the desktop takes it: the standings worked out from the feedback given.
fn input_of(given: &Value) -> PoolInput {
    let feedback: Vec<Feedback> = serde_json::from_value(given["feedback"].clone()).unwrap();
    PoolInput {
        seeds: serde_json::from_value::<Vec<Seed>>(given["seeds"].clone()).unwrap(),
        searches: given["searches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|search| TagSearch {
                label: search["label"].as_str().unwrap().into(),
                tags: strings(&search["tags"]),
                operator: if search["operator"] == "and" { Operator::And } else { Operator::Or },
            })
            .collect(),
        weights: given["weights"].as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), pair[1].as_f64().unwrap())).collect(),
        owned: strings(&given["owned"]).into_iter().collect(),
        owned_songs: strings(&given["ownedSongs"]).into_iter().collect(),
        standings: standings(&feedback, given["now"].as_i64().unwrap()),
        blocked_ids: strings(&given["blockedIds"]).into_iter().collect::<HashSet<_>>(),
        popularity: serde_json::from_value::<Popularity>(given["popularity"].clone()).unwrap(),
        edition: given["edition"].clone(),
        count: given["count"].as_u64().unwrap() as usize,
    }
}

fn fault_word(unbuilt: Unbuilt) -> Value {
    match unbuilt {
        Unbuilt::Stopped => json!("stopped"),
        Unbuilt::Fault(fault) => serde_json::to_value(fault).unwrap(),
    }
}

/// One build as the desktop makes it from the phone's log: what it made, its report, its steps,
/// how often it said it was naming, and what it asked unlike the phone.
fn build(case: &Value, sources: &dyn Sources, recorded: &Recorded) -> (Value, Value, Vec<Step>, usize) {
    let report = Mutex::new(Value::Null);
    let steps = Mutex::new(Vec::new());
    let naming = Mutex::new(0);
    let stopped = || recorded.stopped.load(Ordering::SeqCst);
    let hooks = Hooks {
        stopped: &stopped,
        side_by_side: SideBySide::InTurn,
        on_step: &|step| steps.lock().unwrap().push(step.clone()),
        on_naming: &|| *naming.lock().unwrap() += 1,
        on_report: &|made| *report.lock().unwrap() = serde_json::to_value(made).unwrap(),
    };
    let made = match gather_pool(&input_of(&case["input"]), sources, &hooks) {
        Ok(pool) => serde_json::to_value(pool).unwrap(),
        Err(unbuilt) => json!({ "fault": fault_word(unbuilt) }),
    };
    (made, report.into_inner().unwrap(), steps.into_inner().unwrap(), naming.into_inner().unwrap())
}

/// The cases where a host fails while the phone has other questions to it already on their way
/// (and every build that comes to nothing for its hosts failing):
/// its questions go side by side and are all asked before the first answer comes, where here, in
/// turn, the first failure closes the host before the next question is put (or, the other way, a
/// question the phone's closed host never got is put before the failure is known). What is made of
/// it is held to the phone's all the same; which questions went is not.
const RACES: &[&str] = &["a failure is not kept 0"];

fn phone_made(case: &Value) -> Value {
    if case["pool"].is_null() { json!({ "fault": case["fault"] }) } else { case["pool"].clone() }
}

#[test]
fn gathers_the_pool_as_the_phone_does() {
    for case in DATA["builds"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let recorded = Recorded::of(&case["log"]);
        let (made, report, steps, naming) = build(case, &recorded, &recorded);
        let (left, strange) = recorded.unlike();
        assert_same(&made, &phone_made(case), &format!("{name}: the pool"));
        // A build that came to nothing because its hosts failed: which of the questions were on
        // their way when it gave up is the phone's promises' timing (see RACES).
        if RACES.contains(&name) || case["pool"].is_null() {
            continue;
        }
        assert!(left.is_empty() && strange.is_empty(), "{name}: the phone asked {left:?} and the desktop {strange:?}");
        assert_same(&report, &case["report"], &format!("{name}: the report"));
        assert_eq!(json!(naming), case["naming"], "{name}: naming");
        // The steps in the order the desktop took them, which for the neighbours is the order the
        // phone's answers came back in where they all come back at once.
        let mut desktop: Vec<Value> = steps.iter().map(|step| serde_json::to_value(step).unwrap()).collect();
        let mut phone = case["steps"].as_array().unwrap().clone();
        let key = |step: &Value| format!("{} {} {} {}", step["phase"], step["done"], step["total"], step["artist"]);
        assert_eq!(
            desktop.iter().map(|step| format!("{} {} {}", step["phase"], step["done"], step["total"])).collect::<Vec<_>>(),
            phone.iter().map(|step| format!("{} {} {}", step["phase"], step["done"], step["total"])).collect::<Vec<_>>(),
            "{name}: steps"
        );
        desktop.sort_by_key(|step| step["artist"].to_string());
        phone.sort_by_key(|step| step["artist"].to_string());
        assert_eq!(desktop.iter().map(|step| step["artist"].clone()).collect::<Vec<_>>(), phone.iter().map(|step| step["artist"].clone()).collect::<Vec<_>>(), "{name}: whose steps");
        let _ = key;
    }
}

/// The same builds with the questions put side by side, a thread each, as the app puts them:
/// the same pool.
#[test]
fn gathers_the_same_pool_side_by_side() {
    for case in DATA["builds"].as_array().unwrap().iter().filter(|case| case["fault"].is_null()) {
        let name = case["name"].as_str().unwrap();
        let recorded = Recorded::of(&case["log"]);
        let hooks = Hooks { side_by_side: SideBySide::Threads, ..Hooks::default() };
        let made = serde_json::to_value(gather_pool(&input_of(&case["input"]), &recorded, &hooks).unwrap()).unwrap();
        assert_same(&made, &case["pool"], &format!("{name}: the pool side by side"));
    }
}

#[test]
fn keeps_answers_as_the_phone_does() {
    for case in DATA["sequences"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let cache = memory_cache(crate::discover::pool::MEMORY_LIMIT);
        let clock = Mutex::new(1_000i64);
        let now = || *clock.lock().unwrap();
        for (at, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            *clock.lock().unwrap() += step["later"].as_i64().unwrap();
            let recorded = Recorded::of(&step["log"]);
            let remembering = Remembering { sources: &recorded, cache: &cache, now: &now };
            let hooks = Hooks { side_by_side: SideBySide::InTurn, ..Hooks::default() };
            let given = json!({
                "seeds": [{ "name": "AURORA", "weight": 1, "source": "recent" }, { "name": "Metallica", "weight": 0.69, "source": "recent" },
                    { "name": "Eminem", "weight": 0.47, "source": "recent" }],
                "searches": [], "weights": [], "owned": ["aurora", "metallica", "eminem"], "feedback": [], "now": 2, "blockedIds": [],
                "popularity": "any", "edition": "fixture", "count": 10,
                "ownedSongs": DATA["builds"][0]["input"]["ownedSongs"],
            });
            let made = match gather_pool(&input_of(&given), &remembering, &hooks) {
                Ok(pool) => serde_json::to_value(pool).unwrap(),
                Err(unbuilt) => json!({ "fault": fault_word(unbuilt) }),
            };
            let (left, strange) = recorded.unlike();
            assert_same(&made, &phone_made(step), &format!("{name} {at}"));
            if !RACES.contains(&format!("{name} {at}").as_str()) {
                assert!(left.is_empty() && strange.is_empty(), "{name} {at}: the phone asked {left:?} and the desktop {strange:?}");
            }
        }
    }

    // Only what it has not been told of is asked about, and an artist answered with nothing is
    // not asked about again.
    struct Counting(Mutex<Vec<Vec<String>>>);
    impl Sources for Counting {
        fn resolve(&self, _: &str, _: &[String]) -> Result<Option<String>, Failed> {
            unreachable!()
        }
        fn similar(&self, _: &str) -> Result<Vec<Candidate>, Failed> {
            unreachable!()
        }
        fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
            self.0.lock().unwrap().push(mbids.to_vec());
            Ok(mbids.iter().filter(|mbid| *mbid != "nobody").map(|mbid| (mbid.clone(), 7.)).collect())
        }
        fn facts(&self, _: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
            unreachable!()
        }
        fn find(&self, _: &str) -> Result<Vec<DeezerArtist>, Failed> {
            unreachable!()
        }
        fn related(&self, _: i64) -> Result<Vec<DeezerArtist>, Failed> {
            unreachable!()
        }
        fn top(&self, _: i64, _: usize) -> Result<Vec<DeezerTrack>, Failed> {
            unreachable!()
        }
        fn radio(&self, _: &str, _: Band, _: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
            unreachable!()
        }
        fn details(&self, _: &[String]) -> Result<HashMap<String, Recording>, Failed> {
            unreachable!()
        }
        fn issued(&self, _: &[String]) -> Result<HashMap<String, Issued>, Failed> {
            unreachable!()
        }
        fn tagged(&self, _: &[String], _: Operator, _: Band, _: usize) -> Result<Vec<TaggedRecording>, Failed> {
            unreachable!()
        }
    }
    let counting = Counting(Mutex::new(Vec::new()));
    let cache = memory_cache(crate::discover::pool::MEMORY_LIMIT);
    let remembering = Remembering { sources: &counting, cache: &cache, now: &|| 1 };
    let ask = |ids: &[&str]| {
        let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        json!(remembering.popularity(&ids).unwrap())
    };
    let first = ask(&["a", "nobody"]);
    let second = ask(&["a", "b", "nobody"]);
    let phone = DATA["remembered"].as_array().unwrap();
    let asked = counting.0.lock().unwrap().clone();
    assert_same(&json!([asked[0], first, asked[1], second]), &json!(phone), "asked only what it was not told");

    // Its oldest forgotten when it holds too many, the last written being the newest.
    let small = memory_cache(2);
    for (key, value) in [("a", 1.), ("b", 2.), ("a", 4.), ("c", 3.)] {
        small.set(key, Kept { at: 1, value: Answer::Users(Some(value)) });
    }
    let held: Vec<Value> = ["a", "b", "c"]
        .iter()
        .map(|key| match small.get(key) {
            Some(Kept { value: Answer::Users(Some(value)), .. }) => json!(value),
            _ => Value::Null,
        })
        .collect();
    assert_same(&json!(held), &DATA["evicted"], "forgetting the oldest");
}

#[test]
fn closes_the_radio_as_the_phone_does() {
    let closed = AtomicBool::new(false);
    let knocked = Recorded::of(&json!([{ "kind": "radio", "args": ["x", { "begin": 0, "end": 100 }, { "artists": 0, "recordings": 1 }],
        "error": { "status": 401 } }]));
    let door = Closing { sources: &knocked, closed: &closed };
    let refused = door.radio("x", Band { begin: 0, end: 100 }, RadioSize { artists: 0, recordings: 1 }).unwrap_err();
    assert_eq!(json!(refused.status_of()), DATA["door"]["knocked"]["status"]);
    assert_eq!(closed.load(Ordering::SeqCst), DATA["door"]["closed"].as_bool().unwrap());
    // Closed, it is not asked again: the refusal is said here.
    let nobody = Recorded::of(&json!([]));
    let door = Closing { sources: &nobody, closed: &closed };
    let after = door.tagged(&["a".to_string()], Operator::Or, Band { begin: 0, end: 100 }, 1).unwrap_err();
    assert_eq!(json!(after.status_of()), DATA["door"]["after"]["status"]);
    assert!(nobody.unlike().1.is_empty());
    // And a build with Deezer answering comes out whole behind a closed door.
    let case = &DATA["closed"];
    let recorded = Recorded::of(&case["log"]);
    let door = Closing { sources: &recorded, closed: &closed };
    let (made, report, _, _) = build(case, &door, &recorded);
    assert_same(&made, &case["pool"], "a closed door");
    assert_same(&report, &case["report"], "a closed door's report");
}

#[test]
fn reads_names_and_ranges_as_the_phone_does() {
    for case in DATA["named"].as_array().unwrap() {
        let found: Vec<DeezerArtist> = serde_json::from_value(case[0].clone()).unwrap();
        let name = case[1].as_str().unwrap();
        assert_eq!(json!(same_artist(&found, name).map(|artist| artist.id)), case[2], "{name} {}", case[0]);
    }
    for case in DATA["tilt"].as_array().unwrap() {
        let popularity: Popularity = serde_json::from_value(case[0].clone()).unwrap();
        assert_eq!(popularity_tilt(popularity, case[1].as_f64().unwrap()), case[2].as_f64().unwrap(), "{case}");
    }
    for (word, band) in DATA["bands"].as_object().unwrap() {
        let popularity: Popularity = serde_json::from_value(json!(word)).unwrap();
        assert_eq!(band_json(band_of(popularity)), *band, "{word}");
    }
    let _ = BuildFault::Nothing;
}

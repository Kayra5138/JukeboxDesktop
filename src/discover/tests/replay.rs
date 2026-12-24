//! The phone's own runs of Discover's mind, replayed (data/discover/core.json, written by
//! scripts/discover/core.mjs): every event the phone's core.test.ts and view.test.ts sent through
//! its reduce, and walks of made-up events, each with the state the phone made of it, the things
//! it said to do, when it would wake and what it wanted; the views the phone made of states, its
//! failures in words, its lists from before as it reads them, and its faults. The desktop's
//! reducer, given the same events, has to make the same of each, step for step.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use serde_json::{Map, Value, json};

use crate::discover::core::{
    Dry, Event, Item, Kept, State, confirmable, playable, reduce, staged_progress, wake_at, wanted,
};
use crate::discover::policy::DiscoverSettings;
use crate::discover::view::{DiscoverView, failure_text, view_cache, view_of};

/// The phone's recording, its songs, rows and jobs put back where they are named.
pub struct Phone {
    pub raw: Value,
    tables: HashMap<char, Vec<Value>>,
}

pub static PHONE: LazyLock<Phone> = LazyLock::new(|| {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/discover/core.json");
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("data/discover/core.json is there")).unwrap();
    let mut phone = Phone { raw, tables: HashMap::new() };
    for (kind, name) in [('s', "songs"), ('i', "items"), ('j', "jobs")] {
        let table = phone.raw[name].as_array().unwrap().clone();
        phone.tables.insert(kind, table);
    }
    phone
});

impl Phone {
    /// [value] with every `$s3`, `$i12`, `$j40` put back as the song, row or job it names.
    pub fn whole(&self, value: &Value) -> Value {
        match value {
            Value::String(name) if name.len() > 2 && name.starts_with('$') => {
                let kind = name[1..].chars().next().unwrap();
                match (self.tables.get(&kind), name[2..].parse::<usize>()) {
                    (Some(table), Ok(at)) => self.whole(&table[at]),
                    _ => value.clone(),
                }
            }
            Value::Array(all) => Value::Array(all.iter().map(|one| self.whole(one)).collect()),
            Value::Object(fields) => Value::Object(fields.iter().map(|(key, one)| (key.clone(), self.whole(one))).collect()),
            _ => value.clone(),
        }
    }
}

/// [value] with every whole number written the one way, so that `200` and `200.0` are the same.
pub fn even(value: &Value) -> Value {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0. && f.abs() < 9e15 => json!(f as i64),
            _ => value.clone(),
        },
        Value::Array(all) => Value::Array(all.iter().map(even).collect()),
        Value::Object(fields) => Value::Object(fields.iter().map(|(key, one)| (key.clone(), even(one))).collect()),
        _ => value.clone(),
    }
}

fn to<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The settings as they were, without being made safe: the phone's reducer takes what it is handed.
pub fn settings_of(value: &Value) -> DiscoverSettings {
    let mut others: Map<String, Value> = value.as_object().cloned().unwrap_or_default();
    let number = |others: &mut Map<String, Value>, key: &str| others.remove(key).and_then(|n| n.as_u64()).unwrap_or(0) as u32;
    let count = number(&mut others, "count");
    let refresh_days = number(&mut others, "refreshDays");
    let ready = number(&mut others, "ready");
    let wifi_only = others.remove("wifiOnly").and_then(|b| b.as_bool()).unwrap_or(false);
    let preview = others.remove("preview").and_then(|b| b.as_bool());
    DiscoverSettings { others, preview, count, refresh_days, ready, wifi_only }
}

/// An event as the phone wrote it.
pub fn event_of(value: &Value) -> Event {
    if value["type"] == "settings" {
        return Event::Settings { value: settings_of(&value["value"]) };
    }
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("the event {value} reads: {error}"))
}

fn set_of(value: &Value) -> BTreeSet<String> {
    serde_json::from_value(value.clone()).unwrap()
}

/// The whole state as the export writes it.
pub fn state_json(s: &State) -> Value {
    let dry = s.dry.as_ref().map(|dry| {
        json!({ "pool": Arc::ptr_eq(&dry.pool, &s.pool), "away": Arc::ptr_eq(&dry.away, &s.away), "have": dry.have, "staged": dry.staged })
    });
    json!({
        "settings": to(&s.settings),
        "list": to(&s.list),
        "staged": to(&s.staged),
        "pool": to(s.pool.as_ref()),
        "refreshedAt": s.refreshed_at,
        "retired": s.retired,
        "attemptAt": s.attempt_at,
        "problem": to(&s.problem),
        "fruitlessAt": s.fruitless_at,
        "live": to(&s.live),
        "away": s.away.as_ref(),
        "hidden": s.hidden,
        "building": to(&s.building),
        "intent": to(&s.intent),
        "preview": to(&s.preview),
        "player": to(&s.player),
        "offered": s.offered,
        "network": to(&s.network),
        "paused": s.paused,
        "held": to(&s.held),
        "networkAt": s.network_at,
        "stopping": s.stopping,
        "notice": to(&s.notice),
        "undo": to(&s.undo),
        "jobs": s.jobs,
        "jobsKey": s.jobs_key,
        "jobsRead": s.jobs_read,
        "seeking": s.seeking,
        "repictured": s.repictured,
        "asking": s.asking,
        "keeping": s.keeping,
        "wrong": s.wrong,
        "mending": s.mending,
        "dry": dry,
        "called": s.called,
        "lent": s.lent,
    })
}

fn read<T: serde::de::DeserializeOwned>(value: &Value, key: &str) -> T {
    serde_json::from_value(value[key].clone()).unwrap_or_else(|error| panic!("the state's {key} reads: {error}"))
}

/// A state as the export wrote it: the phone's, to be taken on from.
pub fn state_from(value: &Value) -> State {
    let pool = Arc::new(read::<Vec<_>>(value, "pool"));
    let away = Arc::new(set_of(&value["away"]));
    let dry = (!value["dry"].is_null()).then(|| Dry {
        pool: if value["dry"]["pool"] == true { pool.clone() } else { Arc::new(Vec::new()) },
        away: if value["dry"]["away"] == true { away.clone() } else { Arc::new(BTreeSet::new()) },
        have: value["dry"]["have"].as_u64().unwrap() as usize,
        staged: value["dry"]["staged"].as_u64().unwrap() as usize,
    });
    State {
        settings: settings_of(&value["settings"]),
        list: read(value, "list"),
        staged: read(value, "staged"),
        pool,
        refreshed_at: read(value, "refreshedAt"),
        retired: read(value, "retired"),
        attempt_at: read(value, "attemptAt"),
        problem: read(value, "problem"),
        fruitless_at: read(value, "fruitlessAt"),
        live: read::<BTreeMap<_, _>>(value, "live"),
        away,
        hidden: set_of(&value["hidden"]),
        building: read(value, "building"),
        intent: read(value, "intent"),
        preview: read(value, "preview"),
        player: read(value, "player"),
        offered: set_of(&value["offered"]),
        network: read(value, "network"),
        paused: read(value, "paused"),
        held: read(value, "held"),
        network_at: read(value, "networkAt"),
        stopping: read(value, "stopping"),
        notice: read(value, "notice"),
        undo: read(value, "undo"),
        jobs: read(value, "jobs"),
        jobs_key: read(value, "jobsKey"),
        jobs_read: read(value, "jobsRead"),
        seeking: set_of(&value["seeking"]),
        repictured: set_of(&value["repictured"]),
        asking: set_of(&value["asking"]),
        keeping: set_of(&value["keeping"]),
        wrong: read(value, "wrong"),
        mending: set_of(&value["mending"]),
        dry,
        called: set_of(&value["called"]),
        lent: set_of(&value["lent"]),
    }
}

/// [base] with the fields of [patch] put over it.
fn patched(base: &Value, patch: &Value) -> Value {
    let mut out = base.as_object().cloned().unwrap_or_default();
    for (key, value) in patch.as_object().unwrap() {
        out.insert(key.clone(), value.clone());
    }
    Value::Object(out)
}

/// What differs between two states written out, field by field, for a failure to say.
fn differences(made: &Value, expected: &Value) -> String {
    let mut out = String::new();
    for (key, want) in expected.as_object().unwrap() {
        let got = &made[key];
        if got != want {
            out.push_str(&format!("\n  {key}:\n    desktop {got}\n    phone   {want}"));
        }
    }
    out
}

/// The view as the export writes it.
pub fn view_json(view: &DiscoverView) -> Value {
    json!({
        "entries": view.entries.iter().map(|entry| to(&**entry)).collect::<Vec<_>>(),
        "preview": view.preview.as_ref().map(|preview| to(&**preview)),
        "status": to(&*view.status),
        "notice": view.notice.as_ref().map(|notice| to(&**notice)),
        "settings": to(&view.settings),
    })
}

pub fn place(language: &str) -> usize {
    crate::words::place_of(language).unwrap_or_else(|| panic!("the language {language} is spoken"))
}

/// Every item there is a row for, the list's and the new list's.
fn every_item(s: &State) -> Vec<Item> {
    let mut all = s.list.clone();
    if let Some(staged) = &s.staged {
        all.extend(staged.items.iter().cloned());
    }
    all
}

/// Replays one of the phone's scenarios, holding every step to the phone's; answers how many steps.
fn replay(scenario: &Value) -> usize {
    let phone = &*PHONE;
    let name = scenario["name"].as_str().unwrap();
    let mut expected = Value::Null;
    let mut state: Option<State> = None;
    let mut playable_was: Value = Value::Null;
    let mut confirmable_was: Value = Value::Null;
    let steps = scenario["steps"].as_array().unwrap();
    for (at, step) in steps.iter().enumerate() {
        let here = format!("{name}, step {at}");
        if let Some(set) = step.get("set") {
            expected = patched(&expected, &phone.whole(set));
            state = Some(state_from(&expected));
        }
        let before = state.take().expect("a scenario starts with its state");
        let event_json = phone.whole(&step["event"]);
        let event = event_of(&event_json);
        let now = step["now"].as_i64().unwrap();
        let (next, effects) = reduce(&before, event, now);
        let mut after = phone.whole(&step["after"]);
        if after.get("jobs") == Some(&json!("$event")) {
            after["jobs"] = event_json["jobs"].clone();
        }
        expected = patched(&expected, &after);
        let made = even(&state_json(&next));
        let want = even(&expected);
        assert!(made == want, "{here}: {} made a different state:{}", event_json["type"], differences(&made, &want));
        assert_eq!(even(&to(&effects)), even(&phone.whole(&step["effects"])), "{here}: the things to do");
        assert_eq!(wake_at(&next, now), step["wake"].as_i64(), "{here}: when to wake");
        let wanted: Vec<String> = wanted(&next, now).into_iter().map(|item| item.id).collect();
        assert_eq!(to(&wanted), step["wanted"], "{here}: what is wanted");
        assert_eq!(to(&staged_progress(&next)), step["staged"], "{here}: the new list's progress");
        if let Some(said) = step.get("playable") {
            playable_was = said.clone();
        }
        if let Some(said) = step.get("confirmable") {
            confirmable_was = said.clone();
        }
        let all = every_item(&next);
        assert_eq!(to(&all.iter().map(playable).collect::<Vec<_>>()), playable_was, "{here}: which rows can be played");
        let could: Vec<bool> = all.iter().map(|item| confirmable(&next, item, now)).collect();
        assert_eq!(to(&could), confirmable_was, "{here}: which rows can still be seen");
        state = Some(next);
    }
    if let (Some(state), Some(views)) = (&state, scenario.get("views")) {
        for (language, said) in views.as_object().unwrap() {
            let view = view_of(state, &mut view_cache(), place(language));
            let made = even(&view_json(&view));
            let want = even(&said_here(&phone.whole(said), language));
            assert!(made == want, "{name}: the view in {language}:{}", differences(&made, &want));
        }
    }
    steps.len()
}

/// [value] as the desktop says it in [language]: the phone's lines that speak of the phone are
/// the desktop's own there (data/words/desktop.json, by their place: `discover.status.noLibrary`),
/// and where the phone's view said one, the desktop's says the other.
fn said_here(value: &Value, language: &str) -> Value {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/words");
    let read = |name: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(root.join(name)).unwrap()).unwrap() };
    let phones = read(&format!("{language}.json"));
    let desktop = read("desktop.json");
    let swaps: Vec<(String, String)> = desktop
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| key.starts_with("discover."))
        .filter_map(|(key, by)| {
            let phone = key.split('.').try_fold(&phones, |at, part| at.get(part))?.as_str()?.to_string();
            Some((phone, by.get(language)?.as_str()?.to_string()))
        })
        .collect();
    fn walk(value: &Value, swaps: &[(String, String)]) -> Value {
        match value {
            Value::String(text) => Value::String(swaps.iter().fold(text.clone(), |out, (phone, here)| out.replace(phone, here))),
            Value::Array(items) => Value::Array(items.iter().map(|item| walk(item, swaps)).collect()),
            Value::Object(map) => Value::Object(map.iter().map(|(key, inner)| (key.clone(), walk(inner, swaps))).collect()),
            other => other.clone(),
        }
    }
    walk(value, &swaps)
}

fn scenarios(from: &str) -> Vec<Value> {
    PHONE.raw["scenarios"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|scenario| scenario["name"].as_str().unwrap().starts_with(from))
        .cloned()
        .collect()
}

#[test]
fn the_phones_own_tests_make_the_same_states_step_for_step() {
    let all = scenarios("core.test.ts");
    assert!(all.len() >= 94, "every one of core.test.ts's tests is recorded");
    let steps: usize = all.iter().map(replay).sum();
    assert!(steps > 1000);
}

#[test]
fn the_phones_view_tests_make_the_same_states_step_for_step() {
    let all = scenarios("view.test.ts");
    assert!(!all.is_empty());
    for scenario in &all {
        replay(scenario);
    }
}

#[test]
fn walks_of_made_up_events_make_the_same_states_step_for_step() {
    let all = scenarios("walk");
    assert_eq!(all.len(), 5);
    let steps: usize = all.iter().map(replay).sum();
    assert!(steps > 2500);
}

#[test]
fn every_view_the_phones_tests_made_is_made_the_same() {
    let phone = &*PHONE;
    let views = phone.raw["views"].as_array().unwrap();
    assert!(views.len() > 30);
    for (at, said) in views.iter().enumerate() {
        let state = state_from(&phone.whole(&said["state"]));
        let language = said["language"].as_str().unwrap();
        let made = even(&view_json(&view_of(&state, &mut view_cache(), place(language))));
        let want = even(&said_here(&phone.whole(&said["view"]), language));
        assert!(made == want, "view {at} in {language}:{}", differences(&made, &want));
    }
}

#[test]
fn failures_are_said_as_the_phone_says_them() {
    for said in PHONE.raw["failures"].as_array().unwrap() {
        let failure = &said["failure"];
        let code = failure["code"].as_str().unwrap();
        let detail = failure["detail"].as_str();
        let language = said["language"].as_str().unwrap();
        let text = failure_text(code, detail, place(language));
        assert_eq!(Value::String(text), said_here(&said["text"], language), "{failure}");
    }
}

#[test]
fn lists_from_before_are_read_as_the_phone_reads_them() {
    let all = PHONE.raw["migrations"].as_array().unwrap();
    assert!(all.len() >= 3);
    for said in all {
        let kept = crate::discover::before::migrated(&PHONE.whole(&said["value"]), said["now"].as_i64().unwrap());
        assert_eq!(even(&kept_json(&kept)), even(&PHONE.whole(&said["kept"])), "{}", said["value"]);
    }
}

#[test]
fn faults_are_the_phones_problems() {
    use crate::discover::fault::{Fault, problem_of};
    let all = PHONE.raw["faults"].as_array().unwrap();
    assert!(all.len() >= 10);
    for said in all {
        let fault = &said["fault"];
        let made = Fault {
            discover: fault["discover"].as_str().map(str::to_string),
            aborted: fault["aborted"] == true,
            network: fault["network"] == true,
            slow: fault["slow"] == true,
        };
        let problem = problem_of(&made, said["timedOut"] == true);
        assert_eq!(to(&problem), said["problem"], "{fault}");
    }
}

/// What is kept, as the phone's `Kept` is written.
pub fn kept_json(kept: &Kept) -> Value {
    json!({
        "list": to(&kept.list),
        "staged": to(&kept.staged),
        "pool": to(&kept.pool),
        "refreshedAt": kept.refreshed_at,
        "retired": kept.retired,
        "attemptAt": kept.attempt_at,
        "problem": to(&kept.problem),
        "fruitlessAt": kept.fruitless_at,
    })
}

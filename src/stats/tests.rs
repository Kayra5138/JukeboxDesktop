//! Stats held to the phone's own answers (data/stats.json, from scripts/export-phone.mjs): its
//! periods, columns, figures, credits and readings of a made-up history, worked out by the
//! phone's code in Berlin's zone, where summer time comes and goes.

use rusqlite::Connection;
use serde_json::Value;

use super::artists::{CreditListens, RankBy, count_artists, tally_artists};
use super::clock::Calendar;
use super::history::{self, TopEntry};
use super::period::*;
use crate::credit::{Verdicts, split_credit};

fn data() -> Value {
    serde_json::from_str(include_str!("../../data/stats.json")).unwrap()
}

fn berlin() -> Calendar<chrono_tz::Tz> {
    Calendar::new(chrono_tz::Europe::Berlin)
}

fn period(id: &str) -> PeriodId {
    PeriodId::named(id).unwrap()
}

fn which(id: &str) -> Which {
    Which::named(id).unwrap()
}

fn range(value: &Value) -> Option<Range> {
    value.as_object().map(|r| Range { since: r["since"].as_i64().unwrap(), until: r["until"].as_i64().unwrap() })
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1e-6 * right.abs().max(1.0)
}

fn listens(value: &Value) -> Vec<Listen> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|l| Listen { at: l["at"].as_i64().unwrap(), seconds: l["seconds"].as_f64().unwrap(), completed: l["completed"].as_i64().unwrap() })
        .collect()
}

/// Every period read every way at moments that try the calendar (the days summer time begins
/// and ends, a leap day, the first moment of a year, on the hour), as the phone reads them:
/// ranges, the period before, titles, columns, and what made-up listens add up to in them.
#[test]
fn reads_periods_as_the_phone_does() {
    let data = data();
    assert_eq!(data["zone"], "Europe/Berlin");
    let calendar = berlin();
    let all = listens(&data["listens"]);
    let readings = data["readings"].as_array().unwrap();
    assert!(readings.len() > 100);
    for reading in readings {
        let (now, id, which) = (reading["now"].as_i64().unwrap(), period(reading["id"].as_str().unwrap()), which(reading["which"].as_str().unwrap()));
        let first = reading["first"].as_i64();
        let case = format!("{id:?} {which:?} at {now} from {first:?}");
        let ranged = calendar.range_of(id, now, which);
        if let Some(phone) = range(&reading["range"]) {
            assert_eq!(ranged, phone, "range of {case}");
        }
        assert_eq!(calendar.previous_range(id, now, which), range(&reading["previous"]), "previous of {case}");
        assert_eq!(calendar.title_of(id, now, which), reading["title"].as_str().unwrap(), "title of {case}");
        assert_eq!(comparison_of(id, which), reading["comparison"].as_str().unwrap(), "comparison of {case}");
        let buckets = calendar.buckets_of(id, now, first, which);
        let phone: Vec<Bucket> = reading["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| Bucket {
                start: b["start"].as_i64().unwrap(),
                end: b["end"].as_i64().unwrap(),
                label: b["label"].as_str().unwrap().into(),
                major: b["major"].as_bool().unwrap(),
            })
            .collect();
        assert_eq!(buckets, phone, "columns of {case}");
        let totals = tally(&all, &buckets);
        for (total, phone) in totals.iter().zip(reading["tally"].as_array().unwrap()) {
            assert_eq!(total.plays, phone["plays"].as_i64().unwrap(), "tally of {case}");
            assert!(close(total.seconds, phone["seconds"].as_f64().unwrap()), "tally of {case}");
        }
        let heard: Vec<Listen> = all.iter().copied().filter(|l| l.at >= ranged.since && l.at < ranged.until).collect();
        assert_eq!(calendar.busiest_hour(&heard).map(|h| h as i64), reading["busiestHour"].as_i64(), "busiest hour of {case}");
        assert_eq!(calendar.longest_streak(&heard), reading["longestStreak"].as_i64().unwrap(), "streak of {case}");
        for (hour, phone) in calendar.by_hour(&heard).iter().zip(reading["byHour"].as_array().unwrap()) {
            assert!(close(*hour, phone.as_f64().unwrap()), "hours of {case}");
        }
    }
}

#[test]
fn writes_figures_as_the_phone_does() {
    let data = data();
    for pair in data["durations"].as_array().unwrap() {
        assert_eq!(format_duration(pair[0].as_f64().unwrap()), pair[1].as_str().unwrap(), "{pair}");
    }
    for case in data["changes"].as_array().unwrap() {
        assert_eq!(change_between(case[0].as_f64().unwrap(), case[1].as_f64().unwrap()), case[2].as_i64(), "{case}");
    }
    for pair in data["hours"].as_array().unwrap() {
        assert_eq!(format_hour(pair[0].as_u64().unwrap() as usize), pair[1].as_str().unwrap());
    }
    for pair in data["narrow"].as_array().unwrap() {
        assert_eq!(narrow_month(pair[0].as_str().unwrap()), pair[1].as_str().unwrap());
    }
}

/// What a catalogue has said, as the shared database keeps it: the folded credit.
fn verdicts_of(said: &serde_json::Map<String, Value>) -> Verdicts {
    let database = Connection::open_in_memory().unwrap();
    crate::db::migrate(&database).unwrap();
    for (credit, one) in said {
        database
            .execute(
                "INSERT INTO artist_credits (credit, one_artist, fetched_at) VALUES (?, ?, 1)",
                rusqlite::params![crate::text::fold_for_match(credit), one.as_bool().unwrap() as i64],
            )
            .unwrap();
    }
    Verdicts::read(&database)
}

/// The credits split with a catalogue's verdicts as well as without (credit.rs holds the rules
/// alone to the library's own cases).
#[test]
fn splits_credits_with_verdicts_as_the_phone_does() {
    let data = data();
    let verdicts = verdicts_of(data["verdicts"].as_object().unwrap());
    let strings = |v: &Value| v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect::<Vec<_>>();
    for case in data["credits"].as_array().unwrap() {
        let credit = case[0].as_str().unwrap();
        assert_eq!(split_credit(Some(credit), None), strings(&case[1]), "{credit:?}");
        assert_eq!(split_credit(Some(credit), Some(&verdicts)), strings(&case[2]), "{credit:?} with verdicts");
    }
}

fn entries(value: &Value, label: &str) -> Vec<TopEntry> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|e| TopEntry {
            key: e["key"].as_str().unwrap().into(),
            label: e[label].as_str().unwrap().into(),
            detail: e["detail"].as_str().map(String::from),
            play_count: e["playCount"].as_i64().unwrap(),
            total_seconds: e["totalSeconds"].as_f64().unwrap(),
            sample: e["sample"].as_str().map(String::from),
        })
        .collect()
}

fn same_entries(ours: &[TopEntry], phone: &[TopEntry], what: &str) {
    assert_eq!(ours.len(), phone.len(), "{what}: {ours:?}");
    for (ours, phone) in ours.iter().zip(phone) {
        assert!(close(ours.total_seconds, phone.total_seconds), "{what}: {ours:?} against {phone:?}");
        let mut ours = ours.clone();
        ours.total_seconds = phone.total_seconds;
        assert_eq!(&ours, phone, "{what}");
    }
}

/// Counting by artist over a credit's listens, each name given the whole listen.
#[test]
fn tallies_artists_as_the_phone_does() {
    let data = data();
    let tallied = &data["tallied"];
    let rows: Vec<CreditListens> = tallied["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| CreditListens {
            artist: r["artist"].as_str().unwrap().into(),
            title: r["title"].as_str().map(String::from),
            track_id: r["trackId"].as_str().unwrap().into(),
            plays: r["plays"].as_i64().unwrap(),
            seconds: r["seconds"].as_f64().unwrap(),
        })
        .collect();
    let none = Verdicts::default();
    let as_entries = |tallies: Vec<super::artists::ArtistTally>| -> Vec<TopEntry> {
        tallies
            .into_iter()
            .map(|a| TopEntry { key: a.key, label: a.label, detail: None, play_count: a.play_count, total_seconds: a.total_seconds, sample: a.sample })
            .collect()
    };
    same_entries(&as_entries(tally_artists(&rows, &none, 10, RankBy::Plays)), &entries(&tallied["plays"], "label"), "by plays");
    same_entries(&as_entries(tally_artists(&rows, &none, 4, RankBy::Time)), &entries(&tallied["time"], "label"), "by time");
    let count = count_artists(rows.iter().map(|r| (r.artist.as_str(), r.title.as_deref())), &none);
    assert_eq!(count as i64, tallied["count"].as_i64().unwrap());
}

/// The phone's queries, run by the phone in Node's SQLite over a made-up history, and the
/// desktop's over the same rows in its own: summaries, listens, the most played tracks, artists
/// and genres, by plays and by time, over all time, a month, a week and a stretch with nothing.
#[test]
fn reads_the_history_as_the_phone_does() {
    let data = data();
    let database = Connection::open_in_memory().unwrap();
    crate::db::migrate(&database).unwrap();
    let insert = |table: &str, row: &Value| {
        let row = row.as_object().unwrap();
        let names: Vec<&str> = row.keys().map(String::as_str).collect();
        let values: Vec<rusqlite::types::Value> = row
            .values()
            .map(|v| match v {
                Value::Null => rusqlite::types::Value::Null,
                Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                Value::Number(n) if n.is_i64() => rusqlite::types::Value::Integer(n.as_i64().unwrap()),
                Value::Number(n) => rusqlite::types::Value::Real(n.as_f64().unwrap()),
                other => panic!("{other}"),
            })
            .collect();
        let marks = vec!["?"; names.len()].join(", ");
        database
            .execute(&format!("INSERT INTO {table} ({}) VALUES ({marks})", names.join(", ")), rusqlite::params_from_iter(values))
            .unwrap();
    };
    for (table, rows) in [("plays", "plays"), ("track_metadata", "metadata"), ("artist_credits", "verdicts")] {
        for row in data["database"][rows].as_array().unwrap() {
            insert(table, row);
        }
    }
    let verdicts = Verdicts::read(&database);
    assert_eq!(history::first_play_at(&database).unwrap(), data["first"].as_i64());
    for query in data["queries"].as_array().unwrap() {
        let range = range(&query["range"]).unwrap();
        let what = format!("{range:?}");
        let summary = history::summarize(&database, range, &verdicts, &[]).unwrap();
        let phone = &query["summary"];
        assert_eq!(summary.play_count, phone["playCount"].as_i64().unwrap(), "{what}");
        assert!(close(summary.total_seconds, phone["totalSeconds"].as_f64().unwrap()), "{what}");
        assert_eq!(summary.distinct_tracks, phone["distinctTracks"].as_i64().unwrap(), "{what}");
        assert_eq!(summary.distinct_artists, phone["distinctArtists"].as_i64().unwrap(), "{what}");
        assert_eq!(summary.completed_count, phone["completedCount"].as_i64().unwrap(), "{what}");
        assert_eq!(history::listens(&database, range, &[]).unwrap(), listens(&query["listens"]), "{what}");
        same_entries(&history::top_tracks(&database, 8, range, RankBy::Plays, &[]).unwrap(), &entries(&query["tracks"]["plays"], "label"), &what);
        same_entries(&history::top_tracks(&database, 3, range, RankBy::Time, &[]).unwrap(), &entries(&query["tracks"]["time"], "label"), &what);
        same_entries(
            &history::top_artists(&database, 8, range, RankBy::Plays, &verdicts, &[]).unwrap(),
            &entries(&query["artists"]["plays"], "label"),
            &what,
        );
        same_entries(
            &history::top_artists(&database, 5, range, RankBy::Time, &verdicts, &[]).unwrap(),
            &entries(&query["artists"]["time"], "label"),
            &what,
        );
        same_entries(&history::top_genres(&database, 8, range, RankBy::Plays, &[]).unwrap(), &entries(&query["genres"]["plays"], "genre"), &what);
        same_entries(&history::top_genres(&database, 2, range, RankBy::Time, &[]).unwrap(), &entries(&query["genres"]["time"], "genre"), &what);

        // The recap's readings, some tracks left out as it leaves out the tapes (leavingOut).
        let skipped = &query["skipped"];
        let skip: Vec<String> = skipped["skip"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect();
        let summary = history::summarize(&database, range, &verdicts, &skip).unwrap();
        assert_eq!(summary.play_count, skipped["summary"]["playCount"].as_i64().unwrap(), "{what}");
        assert_eq!(summary.distinct_artists, skipped["summary"]["distinctArtists"].as_i64().unwrap(), "{what}");
        assert_eq!(history::listens(&database, range, &skip).unwrap(), listens(&skipped["listens"]), "{what}");
        same_entries(&history::top_tracks(&database, 30, range, RankBy::Time, &skip).unwrap(), &entries(&skipped["tracks"], "label"), &what);
        same_entries(&history::top_artists(&database, 30, range, RankBy::Time, &verdicts, &skip).unwrap(), &entries(&skipped["artists"], "label"), &what);
        same_entries(&history::top_genres(&database, 30, range, RankBy::Time, &skip).unwrap(), &entries(&skipped["genres"], "genre"), &what);
        let heard = crate::recap::read::heard_in(&database, range, &skip).unwrap();
        let phone_heard: Vec<crate::recap::more::HeardPlay> = serde_json::from_value(skipped["heard"].clone()).unwrap();
        assert_eq!(heard, phone_heard, "{what}");
        let mut firsts = crate::recap::read::first_heard_by_credit(&database, &skip).unwrap();
        let mut phone_firsts: Vec<crate::recap::more::CreditFirst> = serde_json::from_value(skipped["firsts"].clone()).unwrap();
        // Grouped rows come in whatever order the database keeps them.
        let key = |row: &crate::recap::more::CreditFirst| (row.artist.clone(), row.title.clone());
        firsts.sort_by_key(key);
        phone_firsts.sort_by_key(key);
        assert_eq!(firsts, phone_firsts, "{what}");
    }
}

/// The page's own sums (ListeningScreen.tsx's countedDays, daysIn, calendarDays): a week still
/// running counted to today, a week with the clocks put forward still seven days.
#[test]
fn counts_days_as_the_phone_does() {
    let calendar = berlin();
    let at = |d: i32, h: i32| calendar.make(2026, 2, d, h, 0, 0, 0);
    // The week of 23–29 March 2026, the clocks forward on its Sunday: seven days, 167 hours.
    let week = calendar.range_of(PeriodId::Week, at(25, 12), Which::This);
    assert_eq!(calendar.days_in(week), 7);
    let buckets = calendar.buckets_of(PeriodId::Week, at(25, 12), None, Which::This);
    assert_eq!(calendar.counted_days(&buckets, at(25, 12), None), 3);
    // From the first listen of all, where the history begins inside the period.
    assert_eq!(calendar.counted_days(&buckets, at(25, 12), Some(at(24, 23))), 2);
    assert_eq!(calendar.counted_days(&buckets, at(29, 23), None), 7);
}

/// The names under the chart's columns: the one read keeps its name, and no two closer than a
/// name is wide.
#[test]
fn names_columns_that_fit() {
    let calendar = berlin();
    let month = calendar.buckets_of(PeriodId::Month, calendar.make(2026, 2, 10, 0, 0, 0, 0), None, Which::This);
    // Wide: every week's first day.
    assert_eq!(super::labelled(&month, 20.0, 32.0, None), vec![0, 7, 14, 21, 28]);
    // The 10th read: it and those far enough from it.
    
    // Narrow: thinned to what fits.
    assert_eq!(super::labelled(&month, 5.0, 32.0, None), vec![0, 7, 14, 21, 28]);
    assert_eq!(super::labelled(&month, 4.0, 32.0, None), vec![0, 14, 28]);
    assert!(super::labelled(&month, 0.0, 32.0, None).is_empty());
}

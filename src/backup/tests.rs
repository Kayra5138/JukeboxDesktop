//! The phone's tests of bringing a backup in (src/lib/backup/__tests__/backup.test.ts), those
//! that apply to the desktop, and the phone's own outputs on a made-up backup that tries every
//! rule (data/backup.json, from scripts/export-phone.mjs).

use std::collections::{BTreeMap, HashMap};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::apply::{artwork_name, hash, merge_tables, referenced_artwork, remap_tables, summarise};
use super::format::{BACKUP_FORMAT, BackupTrack, Cell, Kind, Row, TABLES, Tables, columns, parse_backup};
use super::matching::{LocalTrack, match_tracks};
use super::store::{Mode, holds_anything, read_settings, read_tables, restore};
use super::*;

const HOME: &str = "file:///data/user/0/app/files/album-artwork/";

/// A row of [table] from JSON, every column of the format in its order, as cleanRow makes one.
fn row(table: &str, given: Value) -> Row {
    let given = given.as_object().unwrap();
    let mut row = Row::default();
    for column in columns(table) {
        let value = match given.get(column.name) {
            None | Some(Value::Null) => Cell::Null,
            Some(Value::String(text)) => Cell::Text(text.clone()),
            Some(number) => match column.kind {
                Kind::Int => Cell::Int(number.as_f64().unwrap() as i64),
                _ => Cell::Real(number.as_f64().unwrap()),
            },
        };
        row.cells.push((column.name, value));
    }
    row
}

fn play(track: &str, at: i64) -> Row {
    play_with(track, at, json!({}))
}

fn play_with(track: &str, at: i64, extra: Value) -> Row {
    let mut given = json!({
        "track_id": track, "title": format!("song {track}"), "artist": "Somebody", "filename": format!("{track}.mp3"),
        "started_at": at, "seconds_played": 120, "completed": 1, "source": null,
    });
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    row("plays", given)
}

fn skip(track: &str, at: i64) -> Row {
    row("skips", json!({ "track_id": track, "title": "s", "artist": null, "started_at": at, "seconds_played": 4.5, "duration_sec": 200 }))
}

fn details(track: &str, status: &str, fetched: i64, extra: Value) -> Row {
    let mut given = json!({ "track_id": track, "status": status, "title": format!("title {status}"), "fetched_at": fetched });
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    row("track_metadata", given)
}

fn tag(track: &str, name: &str, position: i64) -> Row {
    row("track_tags", json!({ "track_id": track, "tag": name, "position": position, "source": "lookup" }))
}

fn lyric(track: &str, plain: Option<&str>, fetched: i64, source: &str) -> Row {
    row(
        "track_lyrics",
        json!({ "track_id": track, "plain": plain, "fetched_at": fetched, "source": source, "offset_ms": 0 }),
    )
}

fn list(id: i64, name: &str, extra: Value) -> Row {
    let mut given = json!({ "id": id, "name": name, "created_at": 1, "updated_at": 1 });
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    row("playlists", given)
}

fn entry(playlist: i64, track: &str, position: i64) -> Row {
    row("playlist_tracks", json!({ "playlist_id": playlist, "track_id": track, "position": position, "added_at": 5 }))
}

fn show(feed: &str, extra: Value) -> Row {
    let mut given = json!({
        "feed_url": feed, "title": format!("Show {feed}"), "subscribed_at": 1, "auto_download": 1, "keep": 3,
        "fetch_next": 0, "next_count": 3, "folder": format!("Show {feed}"),
    });
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    row("podcasts", given)
}

fn mark(track: &str, at: f64, note: Option<&str>) -> Row {
    row("tape_marks", json!({ "track_id": track, "position_sec": at, "note": note, "created_at": 9 }))
}

fn tables(given: Vec<(&str, Vec<Row>)>) -> Tables {
    given.into_iter().fold(Tables::empty(), |tables, (name, rows)| tables.with(name, rows))
}

fn local(id: &str, filename: &str, extra: Value) -> LocalTrack {
    let mut track = LocalTrack {
        id: id.into(),
        filename: Some(filename.into()),
        folder: Some("Music/".into()),
        title: Some(filename.trim_end_matches(".mp3").into()),
        artist: Some("Somebody".into()),
        duration_sec: 200.,
    };
    let extra = extra.as_object().unwrap();
    if let Some(v) = extra.get("folder") {
        track.folder = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("title") {
        track.title = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("artist") {
        track.artist = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("durationSec") {
        track.duration_sec = v.as_f64().unwrap();
    }
    track
}

fn backed(id: &str, filename: Option<&str>, extra: Value) -> BackupTrack {
    let mut track = BackupTrack {
        id: id.into(),
        filename: filename.map(String::from),
        folder: Some("Music/".into()),
        title: filename.map(|f| f.trim_end_matches(".mp3").into()),
        artist: Some("Somebody".into()),
        duration_sec: Some(200.),
    };
    let extra = extra.as_object().unwrap();
    if let Some(v) = extra.get("folder") {
        track.folder = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("filename") {
        track.filename = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("title") {
        track.title = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("artist") {
        track.artist = v.as_str().map(String::from);
    }
    if let Some(v) = extra.get("durationSec") {
        track.duration_sec = v.as_f64();
    }
    track
}

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

// Reading a backup.

fn wrap(body: Value) -> String {
    let mut document = json!({ "format": BACKUP_FORMAT, "tables": {} });
    for (key, value) in body.as_object().unwrap() {
        document[key] = value.clone();
    }
    document.to_string()
}

fn as_json(row: &Row) -> Value {
    Value::Object(
        row.cells
            .iter()
            .map(|(name, cell)| {
                let value = match cell {
                    Cell::Null => Value::Null,
                    Cell::Text(text) => json!(text),
                    Cell::Int(n) => json!(n),
                    Cell::Real(n) => json!(n),
                };
                (name.to_string(), value)
            })
            .collect(),
    )
}

#[test]
fn refuses_a_file_that_is_not_one() {
    for text in ["not json", "[]", r#"{"hello":1}"#] {
        assert_eq!(parse_backup(text).unwrap_err().0, format::not_a_backup());
    }
}

#[test]
fn refuses_one_from_a_newer_version_and_says_to_update() {
    let error = parse_backup(&json!({ "format": BACKUP_FORMAT + 1., "tables": {} }).to_string()).unwrap_err();
    assert!(error.0.contains("newer Jukebox"));
}

#[test]
fn keeps_a_whole_row_and_leaves_out_one_that_cannot_be_made_whole() {
    let backup = parse_backup(&wrap(json!({ "tables": { "plays": [
        as_json(&play("1", 10)), { "track_id": "2", "title": "no clock on it" }, "junk", null
    ] } })))
    .unwrap();
    assert_eq!(backup.tables.of("plays"), &vec![play("1", 10)]);
}

#[test]
fn takes_only_the_columns_it_knows_each_as_the_kind_it_should_be() {
    let mut given = as_json(&play("1", 10));
    given["started_at"] = json!(10.9);
    given["seconds_played"] = json!(12.5);
    given["extra"] = json!("x");
    given["artist"] = json!(42);
    let backup =
        parse_backup(&wrap(json!({ "tables": { "plays": [given], "a_table_from_the_future": [{ "anything": true }] } })))
            .unwrap();
    let read = &backup.tables.of("plays")[0];
    assert!(read.cells.iter().all(|(name, _)| *name != "extra"));
    assert_eq!(read.get("started_at"), &Cell::Int(10), "a whole number column is made whole");
    assert_eq!(read.get("seconds_played"), &Cell::Real(12.5));
    assert_eq!(read.get("artist"), &Cell::Text("42".into()), "a number where text belongs is read as text");
    assert!(!backup.tables.0.contains_key("a_table_from_the_future"));
}

#[test]
fn gives_old_rows_what_they_lack_as_the_phone_does() {
    let old = json!({ "track_id": "1", "plain": "la", "synced": null, "fetched_at": 3 });
    let read = parse_backup(&wrap(json!({ "tables": { "track_lyrics": [old] } }))).unwrap();
    assert_eq!(read.tables.of("track_lyrics")[0].get("offset_ms"), &Cell::Int(0));

    let old = json!({ "id": "recording", "song_key": "artist|song", "title": "Song", "artist": "Artist", "reason": "blocked", "until_at": null });
    let mut dated = old.clone();
    dated["id"] = json!("other");
    dated["created_at"] = json!(77);
    let read = parse_backup(&wrap(json!({ "tables": { "discover_exclusions": [old, dated] } }))).unwrap();
    assert_eq!(read.tables.of("discover_exclusions")[0].get("created_at"), &Cell::Null);
    assert_eq!(read.tables.of("discover_exclusions")[1].get("created_at"), &Cell::Int(77));

    let read = parse_backup(&wrap(json!({ "tables": { "podcasts": [{ "feed_url": "https://feed", "title": "A show", "subscribed_at": 1 }] } }))).unwrap();
    let show = &read.tables.of("podcasts")[0];
    let ways: Vec<&Cell> = ["auto_download", "keep", "fetch_next", "next_count"].iter().map(|c| show.get(c)).collect();
    assert_eq!(ways, [&Cell::Int(1), &Cell::Int(3), &Cell::Int(0), &Cell::Int(3)]);
}

#[test]
fn leaves_behind_the_settings_that_describe_the_phone_and_any_connection() {
    let backup = parse_backup(&wrap(json!({ "settings": {
        "player:repeat": "all", "library:root": "Music/Mine", "youtube:playlist-imports:v1": "[]", "not:text": 5,
        "listenbrainz:token": "somebody-elses", "listenbrainz:user": "somebody", "stats:period": "year",
    } })))
    .unwrap();
    let wanted: BTreeMap<String, String> =
        [("player:repeat", "all"), ("stats:period", "year")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(backup.settings, wanted);
}

// Finding a song again.

fn library() -> Vec<LocalTrack> {
    vec![local("7", "a.mp3", json!({})), local("8", "b.mp3", json!({ "folder": "Music/Sub/" }))]
}

#[test]
fn is_itself_when_the_id_and_the_file_name_both_agree() {
    assert_eq!(match_tracks(&[backed("7", Some("a.mp3"), json!({}))], &library()).get("7").unwrap(), "7");
}

#[test]
fn does_not_trust_a_number_that_now_belongs_to_a_different_file() {
    let found = match_tracks(&[backed("7", Some("b.mp3"), json!({ "folder": "Music/Sub/" }))], &library());
    assert_eq!(found.get("7").unwrap(), "8");
}

#[test]
fn finds_a_file_that_moved_to_another_folder_by_its_name() {
    let found = match_tracks(&[backed("40", Some("a.mp3"), json!({ "folder": "Elsewhere/" }))], &library());
    assert_eq!(found.get("40").unwrap(), "7");
}

#[test]
fn uses_the_folder_to_choose_between_two_files_with_one_name() {
    let two = [local("1", "intro.mp3", json!({ "folder": "A/" })), local("2", "intro.mp3", json!({ "folder": "B/" }))];
    assert_eq!(match_tracks(&[backed("9", Some("intro.mp3"), json!({ "folder": "B/" }))], &two).get("9").unwrap(), "2");
    let unsure = backed("9", Some("intro.mp3"), json!({ "folder": "C/", "title": null }));
    assert!(!match_tracks(&[unsure], &two).contains_key("9"), "two candidates and nothing to choose by is no match");
}

#[test]
fn finds_a_renamed_file_by_what_it_is_and_how_long_it_runs() {
    let renamed = [local("5", "track01.mp3", json!({ "title": "Blue", "artist": "Joni", "durationSec": 181 }))];
    let wanted = backed("90", Some("joni - blue.mp3"), json!({ "title": " blue ", "artist": "JONI", "durationSec": 180 }));
    assert_eq!(match_tracks(std::slice::from_ref(&wanted), &renamed).get("90").unwrap(), "5");
    let longer = BackupTrack { duration_sec: Some(240.), ..wanted };
    assert!(!match_tracks(&[longer], &renamed).contains_key("90"), "the same title a minute longer is another recording");
}

#[test]
fn lets_two_old_ids_be_the_one_song_they_now_are() {
    let found = match_tracks(&[backed("7", Some("a.mp3"), json!({})), backed("300", Some("a.mp3"), json!({}))], &library());
    assert_eq!(found.get("7").unwrap(), "7");
    assert_eq!(found.get("300").unwrap(), "7");
}

#[test]
fn leaves_alone_what_is_not_here() {
    assert!(match_tracks(&[backed("1", Some("gone.mp3"), json!({ "title": "Gone" }))], &library()).is_empty());
}

fn intro() -> LocalTrack {
    local("5", "01 - Intro.mp3", json!({ "folder": "Music/Kid A/", "title": "Intro", "artist": "One", "durationSec": 62 }))
}

/// What a deleted song looks like in a backup: its last listen, and no more.
fn gone(id: &str, extra: Value) -> BackupTrack {
    let mut given = json!({ "folder": null, "durationSec": null, "title": "Intro", "artist": "One" });
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    backed(id, Some("01 - Intro.mp3"), given)
}

#[test]
fn does_not_take_two_songs_for_one_because_their_files_share_a_name() {
    let mine = backed("20", Some("01 - Intro.mp3"), json!({ "folder": "Music/Kid A/", "title": "Intro", "artist": "One", "durationSec": 62 }));
    let other = backed("21", Some("01 - Intro.mp3"), json!({ "folder": "Music/Low/", "title": "Intro", "artist": "Two", "durationSec": 95 }));
    let found = match_tracks(&[mine, other.clone()], &[intro()]);
    assert_eq!(found.get("20").unwrap(), "5");
    assert!(!found.contains_key("21"), "half a minute longer is another song, whatever it is called");
    assert!(!match_tracks(&[other], &[intro()]).contains_key("21"));
}

#[test]
fn does_not_believe_the_folder_either_when_the_length_says_otherwise() {
    let wanted = backed("20", Some("01 - Intro.mp3"), json!({ "folder": "Music/Kid A/", "durationSec": 140 }));
    assert!(!match_tracks(&[wanted], &[intro()]).contains_key("20"));
}

#[test]
fn takes_the_title_and_artist_for_a_deleted_song_which_has_no_length() {
    let found = match_tracks(&[gone("30", json!({})), gone("31", json!({ "artist": "Two" }))], &[intro()]);
    assert_eq!(found.get("30").unwrap(), "5");
    assert!(!found.contains_key("31"), "the name fits two songs and the artist only one");
}

#[test]
fn still_joins_a_history_that_a_moved_file_split_in_two() {
    let moved = backed("5", Some("01 - Intro.mp3"), json!({ "folder": "Music/Kid A/", "durationSec": 62 }));
    let found = match_tracks(&[moved, gone("30", json!({}))], &[intro()]);
    assert_eq!(found.get("5").unwrap(), "5");
    assert_eq!(found.get("30").unwrap(), "5");
}

#[test]
fn places_one_song_on_a_name_alone_and_never_two() {
    let bare = local("6", "intro.mp3", json!({ "title": "intro", "artist": null }));
    let nameless = |id: &str| gone(id, json!({ "filename": "intro.mp3", "title": "intro", "artist": null }));
    let lib = [bare];
    assert_eq!(match_tracks(&[nameless("40")], &lib).get("40").unwrap(), "6", "nothing against it, and nobody else asking");
    assert!(match_tracks(&[nameless("40"), nameless("41")], &lib).is_empty(), "two cannot both be it");
    let found = match_tracks(&[backed("6", Some("intro.mp3"), json!({ "title": "intro", "artist": null })), nameless("40")], &lib);
    assert_eq!(found.get("6").unwrap(), "6");
    assert!(!found.contains_key("40"), "the track is spoken for by a song that could prove it");
}

#[test]
fn does_not_let_a_corrected_title_count_against_a_name() {
    let found = match_tracks(&[gone("30", json!({ "title": "Intro (2009 Remaster)" }))], &[intro()]);
    assert_eq!(found.get("30").unwrap(), "5");
}

#[test]
fn reads_a_length_of_nothing_as_no_length() {
    let unread = local("6", "x.mp3", json!({ "title": "X", "durationSec": 0 }));
    let found = match_tracks(&[backed("50", Some("x.mp3"), json!({ "title": "X", "folder": "Other/" }))], &[unread]);
    assert_eq!(found.get("50").unwrap(), "6");
}

// Re-addressing a backup.

fn two_tracks() -> Vec<BackupTrack> {
    vec![backed("1", Some("1.mp3"), json!({})), backed("2", Some("2.mp3"), json!({}))]
}

#[test]
fn files_everything_under_the_id_the_song_has_here() {
    let given = tables(vec![
        ("plays", vec![play("1", 10)]),
        ("track_tags", vec![tag("1", "rock", 0)]),
        ("track_lyrics", vec![lyric("1", Some("la"), 3, "lookup")]),
    ]);
    let out = remap_tables(&given, &map(&[("1", "501")]), &two_tracks(), HOME).tables;
    for name in ["plays", "track_tags", "track_lyrics"] {
        assert_eq!(out.of(name)[0].text("track_id"), Some("501"));
    }
}

#[test]
fn keeps_a_listen_to_a_song_that_is_not_here_and_never_under_the_old_number() {
    let out = remap_tables(&tables(vec![("plays", vec![play("2", 10), play("2", 20)])]), &map(&[("1", "501")]), &two_tracks(), HOME).tables;
    assert_eq!(out.of("plays").len(), 2);
    let id = out.of("plays")[0].text("track_id").unwrap();
    assert!(regex::Regex::new("^absent:[0-9a-f]{8}$").unwrap().is_match(id));
    assert_eq!(out.of("plays")[1].text("track_id").unwrap(), id, "the same missing song is one song");
}

#[test]
fn keeps_two_missing_songs_apart_when_their_files_had_one_name() {
    let missing = [
        backed("2", Some("01 - Intro.mp3"), json!({ "folder": null, "durationSec": null, "title": "Intro", "artist": "One" })),
        backed("3", Some("01 - Intro.mp3"), json!({ "folder": null, "durationSec": null, "title": "Intro", "artist": "Two" })),
        backed("4", Some("01 - Intro.mp3"), json!({ "folder": null, "durationSec": null, "title": "Intro", "artist": "One" })),
    ];
    let listens = tables(vec![("plays", vec![play("2", 10), play("3", 20), play("4", 30), play("2", 40)])]);
    let ids = |out: &Tables| out.of("plays").iter().map(|r| r.text("track_id").unwrap().to_string()).collect::<Vec<_>>();
    let first = ids(&remap_tables(&listens, &HashMap::new(), &missing, HOME).tables);
    assert_eq!(first.iter().collect::<std::collections::HashSet<_>>().len(), 3, "three songs are three songs");
    assert_eq!(first[3], first[0], "and each is the same song every time");
    assert_eq!(ids(&remap_tables(&listens, &HashMap::new(), &missing, HOME).tables), first);
}

#[test]
fn gives_a_missing_song_the_id_an_earlier_import_gave_it() {
    let alone = remap_tables(&tables(vec![("plays", vec![play("2", 10)])]), &HashMap::new(), &[backed("2", Some("x.mp3"), json!({}))], HOME);
    let among = remap_tables(
        &tables(vec![("plays", vec![play("2", 10), play("3", 20)])]),
        &HashMap::new(),
        &[backed("2", Some("x.mp3"), json!({})), backed("3", Some("x.mp3"), json!({ "title": "Another" }))],
        HOME,
    );
    let id = alone.tables.of("plays")[0].text("track_id").unwrap().to_string();
    assert_eq!(among.tables.of("plays")[0].text("track_id").unwrap(), id);
    let back = remap_tables(&tables(vec![("plays", vec![play(&id, 10)])]), &HashMap::new(), &[backed(&id, Some("x.mp3"), json!({}))], HOME);
    assert_eq!(back.tables.of("plays")[0].text("track_id").unwrap(), id);
}

#[test]
fn drops_what_was_said_about_a_song_that_is_not_here_and_counts_it() {
    let given = tables(vec![
        ("track_tags", vec![tag("2", "rock", 0)]),
        ("track_lyrics", vec![lyric("2", Some("la"), 3, "lookup")]),
        ("playlists", vec![list(1, "Mine", json!({}))]),
        ("playlist_tracks", vec![entry(1, "1", 0), entry(1, "2", 1), entry(99, "1", 0)]),
    ]);
    let out = remap_tables(&given, &map(&[("1", "501")]), &two_tracks(), HOME);
    assert_eq!(out.tables.of("track_tags").len() + out.tables.of("track_lyrics").len(), 0);
    let ids: Vec<_> = out.tables.of("playlist_tracks").iter().map(|r| r.text("track_id").unwrap()).collect();
    assert_eq!(ids, ["501"]);
    assert_eq!(out.dropped, 4, "a tag, a lyric, an entry for a missing song and one for a missing list");
}

#[test]
fn points_pictures_at_this_computer_and_at_nothing_else() {
    let given = tables(vec![
        ("track_metadata", vec![details("1", "matched", 1, json!({ "artwork_url": "file:///data/user/0/other/files/album-artwork/abc.jpg" }))]),
        (
            "playlists",
            vec![
                list(1, "web", json!({ "cover_uri": "https://example.test/c.jpg" })),
                list(2, "insecure", json!({ "cover_uri": "http://example.test/c.jpg" })),
                list(3, "reaching", json!({ "cover_uri": "file:///data/data/another.app/secrets.db", "cover_track_id": "2" })),
            ],
        ),
    ]);
    let out = remap_tables(&given, &map(&[("1", "501")]), &two_tracks(), HOME).tables;
    assert_eq!(out.of("track_metadata")[0].text("artwork_url").unwrap(), format!("{HOME}abc.jpg"));
    let covers: Vec<_> = out.of("playlists").iter().map(|r| r.text("cover_uri")).collect();
    assert_eq!(covers, [Some("https://example.test/c.jpg"), None, None]);
    assert!(out.of("playlists")[2].get("cover_track_id").is_null(), "a cover taken from a song that is not here");
}

#[test]
fn only_ever_takes_a_bare_file_name_out_of_a_picture_reference() {
    let name = |uri: &str| artwork_name(&Cell::Text(uri.into()));
    assert_eq!(name("file:///x/album-artwork/ab12.jpg").as_deref(), Some("ab12.jpg"));
    assert_eq!(name("file:///x/album-artwork/../../databases/jukebox.db"), None);
    assert_eq!(name("file:///x/album-artwork/covers/../../databases/jukebox.db"), None);
    let plain = regex::Regex::new("^[A-Za-z0-9_-][A-Za-z0-9._-]*$").unwrap();
    for hostile in [
        "file:///x/album-artwork/a.jpg?x=/album-artwork/b.jpg",
        "file:///x/album-artwork/a/b.jpg",
        "file:///x/album-artwork/a%2F..%2Fb.jpg",
        "file:///x/album-artwork/a.jpg\n/etc/passwd",
        "file:///x/album-artwork/",
        "content://media/external/album-artwork/a.jpg",
    ] {
        let found = name(hostile);
        assert!(found.as_deref().is_none_or(|n| plain.is_match(n)), "{hostile} gave {found:?}");
    }
    assert_eq!(name("file:///x/album-artwork/.hidden"), None);
    assert_eq!(name("file:///x/elsewhere/ab12.jpg"), None);
    let given = tables(vec![
        ("playlists", vec![list(1, "a", json!({ "cover_uri": format!("{HOME}b.jpg") }))]),
        ("track_metadata", vec![details("1", "matched", 1, json!({ "artwork_url": format!("{HOME}a.jpg") }))]),
    ]);
    assert_eq!(referenced_artwork(&given), ["a.jpg", "b.jpg"]);
}

#[test]
fn makes_one_row_of_two_that_turn_out_to_be_the_same_song() {
    let given = tables(vec![
        ("plays", vec![play("1", 10), play("2", 20)]),
        ("track_metadata", vec![details("1", "matched", 5, json!({})), details("2", "manual", 1, json!({}))]),
        ("track_tags", vec![tag("1", "rock", 0), tag("2", "rock", 0), tag("2", "live", 1)]),
    ]);
    let out = remap_tables(&given, &map(&[("1", "501"), ("2", "501")]), &two_tracks(), HOME).tables;
    assert_eq!(out.of("plays").len(), 2, "both halves of the history are kept");
    let statuses: Vec<_> = out.of("track_metadata").iter().map(|r| r.text("status").unwrap()).collect();
    assert_eq!(statuses, ["manual"]);
    let tags: Vec<_> = out.of("track_tags").iter().map(|r| (r.text("tag").unwrap(), r.get("position").clone())).collect();
    assert_eq!(tags, [("rock", Cell::Int(0)), ("live", Cell::Int(1))]);
}

// Merging a backup into what is here.

fn full() -> Tables {
    tables(vec![
        ("plays", vec![play("1", 10), play("2", 20)]),
        ("skips", vec![skip("1", 15)]),
        ("track_metadata", vec![details("1", "manual", 5, json!({})), details("2", "matched", 6, json!({}))]),
        ("track_tags", vec![tag("1", "rock", 0), tag("1", "live", 1)]),
        ("track_lyrics", vec![lyric("1", Some("la la"), 7, "lookup")]),
        (
            "lyric_translations",
            vec![row("lyric_translations", json!({ "track_id": "1", "target": "en", "source": "tr", "lines": "[]", "translated_at": 8 }))],
        ),
        ("playlists", vec![list(1, "Mine", json!({})), list(2, "rock", json!({ "tag": "rock" }))]),
        ("playlist_tracks", vec![entry(1, "1", 0), entry(1, "2", 1)]),
    ])
}

#[test]
fn changes_nothing_when_the_backup_is_what_it_is_merged_into() {
    assert_eq!(merge_tables(&full(), &full()), full());
}

#[test]
fn adds_listens_together_and_counts_each_once() {
    let merged = merge_tables(&tables(vec![("plays", vec![play("1", 10), play("1", 30)])]), &tables(vec![("plays", vec![play("1", 10), play("1", 20)])]));
    let at: Vec<_> = merged.of("plays").iter().map(|r| r.number("started_at").unwrap()).collect();
    assert_eq!(at, [10., 20., 30.]);
}

#[test]
fn does_not_count_a_listen_twice_because_its_song_has_gone_or_moved_since() {
    let here = tables(vec![
        ("plays", vec![play("1", 10), play("2", 20), play("3", 30), play_with("9", 40, json!({ "filename": "3.mp3" }))]),
        ("skips", vec![skip("2", 25)]),
    ]);
    let described = [
        backed("1", Some("1.mp3"), json!({})),
        backed("2", Some("2.mp3"), json!({})),
        backed("3", Some("3.mp3"), json!({})),
        backed("9", Some("3.mp3"), json!({})),
    ];
    let to = match_tracks(&described, &[local("1", "1.mp3", json!({})), local("9", "3.mp3", json!({}))]);
    let incoming = remap_tables(&here, &to, &described, HOME).tables;
    assert!(incoming.of("plays")[1].text("track_id").unwrap().starts_with("absent:"));
    assert_eq!(incoming.of("plays")[2].text("track_id"), Some("9"));
    assert_eq!(merge_tables(&here, &incoming), here);
}

#[test]
fn keeps_two_listens_here_at_one_moment_and_takes_only_the_extra() {
    let twice = tables(vec![("plays", vec![play("1", 10), play("2", 10)])]);
    assert_eq!(merge_tables(&twice, &twice).of("plays").len(), 2);
    assert_eq!(merge_tables(&tables(vec![("plays", vec![play("1", 10)])]), &twice).of("plays").len(), 2);
    assert_eq!(merge_tables(&twice, &tables(vec![("plays", vec![play("3", 10)])])).of("plays").len(), 3);
}

#[test]
fn tells_apart_two_songs_another_app_put_down_at_the_same_hour() {
    let hour = 1_700_000_000_000;
    let apple = json!({ "source": "apple" });
    let here = tables(vec![("plays", vec![play_with("1", hour, apple.clone())])]);
    let there = tables(vec![("plays", vec![play_with("1", hour, apple.clone()), play_with("2", hour, apple)])]);
    let titles: Vec<_> = merge_tables(&here, &there).of("plays").iter().map(|r| r.text("title").unwrap().to_string()).collect();
    assert_eq!(titles, ["song 1", "song 2"]);
}

#[test]
fn believes_a_hand_over_a_catalogue_and_a_catalogue_over_nothing() {
    let pick = |here: Row, there: Row| {
        merge_tables(&tables(vec![("track_metadata", vec![here])]), &tables(vec![("track_metadata", vec![there])])).of("track_metadata")[0].clone()
    };
    let d = |status: &str, fetched: i64| details("1", status, fetched, json!({}));
    assert_eq!(pick(d("matched", 9), d("manual", 1)).text("status"), Some("manual"));
    assert_eq!(pick(d("manual", 1), d("matched", 9)).text("status"), Some("manual"));
    assert_eq!(pick(d("not_found", 9), d("matched", 1)).text("status"), Some("matched"));
    assert_eq!(pick(d("matched", 1), d("matched", 9)).number("fetched_at"), Some(9.), "the newer of two equals");
    let here = details("1", "matched", 5, json!({ "title": "here" }));
    let there = details("1", "matched", 5, json!({ "title": "there" }));
    assert_eq!(pick(here, there).text("title"), Some("here"), "and what is here on a dead heat");
}

#[test]
fn keeps_corrected_lyrics_then_lyrics_that_have_words_then_the_newer() {
    let pick = |here: Row, there: Row| {
        merge_tables(&tables(vec![("track_lyrics", vec![here])]), &tables(vec![("track_lyrics", vec![there])])).of("track_lyrics")[0].clone()
    };
    assert_eq!(pick(lyric("1", Some("new"), 9, "lookup"), lyric("1", Some("mine"), 1, "manual")).text("plain"), Some("mine"));
    assert_eq!(pick(lyric("1", None, 9, "lookup"), lyric("1", Some("words"), 1, "lookup")).text("plain"), Some("words"));
    assert_eq!(pick(lyric("1", Some("old"), 1, "lookup"), lyric("1", Some("new"), 9, "lookup")).text("plain"), Some("new"));
}

#[test]
fn puts_new_tags_after_the_ones_a_song_already_has_without_rearranging_those() {
    let merged = merge_tables(
        &tables(vec![("track_tags", vec![tag("1", "rock", 0), tag("1", "live", 1)])]),
        &tables(vec![("track_tags", vec![tag("1", "metal", 0), tag("1", "rock", 1), tag("2", "pop", 0)])]),
    );
    let of = |id: &str| {
        merged
            .of("track_tags")
            .iter()
            .filter(|r| r.text("track_id") == Some(id))
            .map(|r| (r.text("tag").unwrap().to_string(), r.number("position").unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(of("1"), [("rock".into(), 0.), ("live".into(), 1.), ("metal".into(), 2.)]);
    assert_eq!(of("2"), [("pop".into(), 0.)]);
}

#[test]
fn keeps_lists_as_the_phone_merges_them() {
    // A list changed here lately stays ahead of an older use of it in the backup.
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(4, "Mine", json!({ "updated_at": 100 }))])]),
        &tables(vec![("playlists", vec![list(1, "Mine", json!({ "updated_at": 10, "used_at": 70 }))])]),
    );
    assert_eq!(merged.of("playlists")[0].number("used_at"), Some(100.));

    // Pinned where either had it pinned, from the earlier time.
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(4, "Mine", json!({})), list(5, "Road", json!({ "pinned_at": 300 }))])]),
        &tables(vec![("playlists", vec![list(1, "Mine", json!({ "pinned_at": 200 })), list(2, "Road", json!({ "pinned_at": 100 }))])]),
    );
    let pinned = |name: &str| merged.of("playlists").iter().find(|r| r.text("name") == Some(name)).unwrap().number("pinned_at");
    assert_eq!(pinned("Mine"), Some(200.));
    assert_eq!(pinned("Road"), Some(100.));

    // Poured into the list of the same name and kind, its cover kept.
    let merged = merge_tables(
        &tables(vec![
            ("playlists", vec![list(4, "Mine", json!({ "cover_uri": format!("{HOME}mine.jpg") }))]),
            ("playlist_tracks", vec![entry(4, "1", 0)]),
        ]),
        &tables(vec![
            ("playlists", vec![list(1, " mine ", json!({ "cover_uri": format!("{HOME}theirs.jpg"), "updated_at": 50, "used_at": 70 }))]),
            ("playlist_tracks", vec![entry(1, "2", 0), entry(1, "1", 1)]),
        ]),
    );
    let lists = merged.of("playlists");
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].number("id"), Some(4.));
    assert_eq!(lists[0].text("cover_uri").unwrap(), format!("{HOME}mine.jpg"));
    assert_eq!(lists[0].number("updated_at"), Some(50.));
    assert_eq!(lists[0].number("used_at"), Some(70.));
    let entries: Vec<_> = merged.of("playlist_tracks").iter().map(|r| (r.get("playlist_id").js(), r.get("track_id").js(), r.get("position").js())).collect();
    assert_eq!(entries, [("4".into(), "1".into(), "0".into()), ("4".into(), "2".into(), "1".into())]);

    // Favorites into favorites, whatever each is called.
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(2, "Favoriler", json!({ "kind": "favorites" }))]), ("playlist_tracks", vec![entry(2, "1", 0)])]),
        &tables(vec![("playlists", vec![list(7, "Liked", json!({ "kind": "favorites" }))]), ("playlist_tracks", vec![entry(7, "2", 0)])]),
    );
    assert_eq!(merged.of("playlists").len(), 1);
    assert_eq!(merged.of("playlists")[0].text("name"), Some("Favoriler"));
    assert_eq!(merged.of("playlist_tracks").len(), 2);

    // A list with no namesake under a free number; one following a tag is not a plain one; a
    // smart one only into a smart one, keeping the rules here; at most one into each.
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(4, "Mine", json!({}))]), ("playlist_tracks", vec![entry(4, "1", 0)])]),
        &tables(vec![("playlists", vec![list(4, "Theirs", json!({}))]), ("playlist_tracks", vec![entry(4, "2", 0)])]),
    );
    let ids: Vec<_> = merged.of("playlists").iter().map(|r| (r.get("id").js(), r.get("name").js())).collect();
    assert_eq!(ids, [("4".into(), "Mine".into()), ("5".into(), "Theirs".into())]);
    let merged = merge_tables(&tables(vec![("playlists", vec![list(1, "rock", json!({}))])]), &tables(vec![("playlists", vec![list(1, "rock", json!({ "tag": "rock" }))])]));
    assert_eq!(merged.of("playlists").len(), 2);
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(1, "Loud", json!({})), list(2, "Quiet", json!({ "kind": "smart", "rules": "here" }))])]),
        &tables(vec![("playlists", vec![list(1, "Loud", json!({ "kind": "smart", "rules": "a" })), list(2, "quiet", json!({ "kind": "smart", "rules": "b" }))])]),
    );
    let lists: Vec<_> = merged.of("playlists").iter().map(|r| (r.get("id").js(), r.get("rules").js())).collect();
    assert_eq!(lists, [("1".into(), "null".into()), ("2".into(), "here".into()), ("3".into(), "a".into())]);
    let merged = merge_tables(
        &tables(vec![("playlists", vec![list(1, "Mix", json!({}))])]),
        &tables(vec![("playlists", vec![list(7, "Mix", json!({})), list(8, "Mix", json!({}))]), ("playlist_tracks", vec![entry(7, "1", 0), entry(8, "2", 0)])]),
    );
    assert_eq!(merged.of("playlists").len(), 2);
    let entries: Vec<_> = merged.of("playlist_tracks").iter().map(|r| (r.get("playlist_id").js(), r.get("track_id").js())).collect();
    assert_eq!(entries, [("1".into(), "1".into()), ("2".into(), "2".into())]);
}

#[test]
fn says_what_a_backup_holds_and_how_much_of_it_can_be_placed() {
    let summary = summarise(&full(), &map(&[("1", "501")]));
    assert_eq!(summary, Summary { songs: 2, found: 1, listens: 2, lists: 2, tagged: 1, lyrics: 1, followed: 0 });
}

#[test]
fn brings_shows_as_they_are_and_marks_under_their_song_here() {
    let out = remap_tables(
        &tables(vec![("podcasts", vec![show("https://feed", json!({}))]), ("tape_marks", vec![mark("old", 10., Some("a")), mark("gone", 20., None)])]),
        &map(&[("old", "new")]),
        &[],
        HOME,
    );
    assert_eq!(out.tables.of("podcasts"), &vec![show("https://feed", json!({}))]);
    assert_eq!(out.tables.of("tape_marks"), &vec![mark("new", 10., Some("a"))]);
    assert_eq!(out.dropped, 1);

    let here = tables(vec![("podcasts", vec![show("https://feed", json!({ "keep": 5 }))]), ("tape_marks", vec![mark("1", 10.2, Some("mine"))])]);
    let there = tables(vec![
        ("podcasts", vec![show("https://feed", json!({ "keep": 1 })), show("https://other", json!({}))]),
        ("tape_marks", vec![mark("1", 10.2, Some("theirs")), mark("1", 10.6, Some("just after")), mark("1", 40., None)]),
    ]);
    let merged = merge_tables(&here, &there);
    let shows: Vec<_> = merged.of("podcasts").iter().map(|r| (r.get("feed_url").js(), r.get("keep").js())).collect();
    assert_eq!(shows, [("https://feed".into(), "5".into()), ("https://other".into(), "3".into())]);
    let marks: Vec<_> = merged.of("tape_marks").iter().map(|r| (r.get("position_sec").js(), r.get("note").js())).collect();
    assert_eq!(marks, [("10.2".into(), "mine".into()), ("10.6".into(), "just after".into()), ("40".into(), "null".into())]);
}

// The database, there and back.

fn database() -> Connection {
    let database = Connection::open_in_memory().unwrap();
    crate::db::migrate(&database).unwrap();
    database
}

fn everything() -> Tables {
    tables(vec![
        ("plays", vec![play("1", 10), play_with("2", 20, json!({ "artist": null, "filename": null }))]),
        ("skips", vec![skip("1", 15)]),
        ("track_metadata", vec![details("1", "manual", 5, json!({ "year": 1999, "artwork_url": format!("{HOME}a.jpg"), "track_number": 3 }))]),
        ("track_tags", vec![row("track_tags", json!({ "track_id": "1", "tag": "rock", "position": 0, "source": "manual" })), tag("1", "live", 1)]),
        (
            "track_lyrics",
            vec![row("track_lyrics", json!({ "track_id": "1", "plain": "la la", "synced": "[00:01.00]la", "fetched_at": 7, "source": "manual", "offset_ms": -250 }))],
        ),
        (
            "lyric_translations",
            vec![row("lyric_translations", json!({ "track_id": "1", "target": "en", "source": "tr", "lines": "[\"x\"]", "translated_at": 8 }))],
        ),
        (
            "playlists",
            vec![
                list(3, "Mine", json!({ "cover_track_id": "1" })),
                list(9, "rock", json!({ "tag": "rock", "cover_uri": format!("{HOME}c.jpg") })),
                list(11, "Loud", json!({ "kind": "smart", "rules": "{\"v\":1}" })),
            ],
        ),
        ("playlist_tracks", vec![entry(3, "1", 0), entry(3, "2", 1)]),
        ("podcasts", vec![show("https://feed", json!({ "fetch_next": 1, "next_count": 2, "checked_at": 4 }))]),
        ("tape_marks", vec![mark("1", 61.5, Some("here")), mark("1", 300., None)]),
        ("set_aside", vec![row("set_aside", json!({ "kind": "track", "key": "1", "added_at": 2 }))]),
    ])
}

fn settings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn all_settings(database: &Connection) -> BTreeMap<String, String> {
    let mut query = database.prepare("SELECT key, value FROM settings").unwrap();
    query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn gives_back_exactly_what_was_put_in() {
    let database = database();
    assert!(!holds_anything(&database).unwrap());
    restore(&database, &everything(), &settings(&[("player:repeat", "all")]), Mode::Replace, false).unwrap();
    assert!(holds_anything(&database).unwrap());
    assert_eq!(read_tables(&database).unwrap(), everything());
    assert_eq!(read_settings(&database).unwrap(), settings(&[("player:repeat", "all")]));
}

#[test]
fn survives_the_whole_trip_through_a_file() {
    let database = database();
    restore(&database, &everything(), &settings(&[("player:repeat", "all")]), Mode::Replace, false).unwrap();
    let read = read_tables(&database).unwrap();
    let file = json!({
        "format": BACKUP_FORMAT, "app": "test", "exportedAt": 1, "tracks": [], "settings": read_settings(&database).unwrap(), "sound": {},
        "tables": read.0.iter().map(|(name, rows)| (name.to_string(), Value::Array(rows.iter().map(as_json).collect()))).collect::<serde_json::Map<_, _>>(),
    });
    let back = parse_backup(&file.to_string()).unwrap();
    let elsewhere = self::database();
    restore(&elsewhere, &back.tables, &back.settings, Mode::Replace, false).unwrap();
    assert_eq!(read_tables(&elsewhere).unwrap(), everything());
}

#[test]
fn merging_leaves_the_listens_here_under_their_numbers_and_what_listenbrainz_has_had() {
    let database = database();
    restore(&database, &tables(vec![("plays", vec![play("1", 10), play("2", 30)])]), &BTreeMap::new(), Mode::Replace, false).unwrap();
    let ids = || -> Vec<(i64, i64)> {
        let mut query = database.prepare("SELECT id, started_at FROM plays ORDER BY id").unwrap();
        query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let before = ids();
    database.execute_batch("INSERT INTO listenbrainz_listens (play_id, state, at) SELECT id, 'sent', 1 FROM plays").unwrap();
    let here = read_tables(&database).unwrap();
    let merged = merge_tables(&here, &tables(vec![("plays", vec![play("1", 10), play("3", 20)])]));
    restore(&database, &merged, &BTreeMap::new(), Mode::Merge, true).unwrap();
    assert_eq!(ids()[..2], before[..]);
    let at: Vec<_> = read_tables(&database).unwrap().of("plays").iter().map(|r| r.number("started_at").unwrap()).collect();
    assert_eq!(at, [10., 20., 30.]);
    let sent: i64 = database.query_row("SELECT count(*) FROM listenbrainz_listens", [], |r| r.get(0)).unwrap();
    assert_eq!(sent, 2);
}

#[test]
fn replaces_what_was_there_rather_than_adding_to_it() {
    let database = database();
    restore(&database, &everything(), &BTreeMap::new(), Mode::Replace, false).unwrap();
    restore(&database, &tables(vec![("plays", vec![play("5", 99)])]), &BTreeMap::new(), Mode::Replace, false).unwrap();
    let now = read_tables(&database).unwrap();
    assert_eq!(now.of("plays"), &vec![play("5", 99)]);
    assert_eq!(now.of("playlists").len() + now.of("track_tags").len() + now.of("track_lyrics").len(), 0);
}

#[test]
fn takes_the_settings_of_a_backup_that_replaces_except_where_the_music_is_and_the_connection() {
    let database = database();
    database
        .execute_batch(
            "INSERT INTO settings (key, value) VALUES ('library:root', 'Music/Here'), ('player:repeat', 'one'),
             ('stats:period', 'week'), ('youtube:playlist-imports:v1', '[{\"playlistId\":3}]'),
             ('listenbrainz:token', 'secret'), ('listenbrainz:user', 'kayra')",
        )
        .unwrap();
    let given = settings(&[("player:repeat", "all"), ("library:root", "Music/There"), ("listenbrainz:token", "from-the-file")]);
    restore(&database, &Tables::empty(), &given, Mode::Replace, false).unwrap();
    assert_eq!(
        all_settings(&database),
        settings(&[("library:root", "Music/Here"), ("listenbrainz:token", "secret"), ("listenbrainz:user", "kayra"), ("player:repeat", "all")])
    );
}

#[test]
fn keeps_the_settings_here_when_merging_and_adds_only_what_was_lacking() {
    let database = database();
    database.execute_batch("INSERT INTO settings (key, value) VALUES ('player:repeat', 'one'), ('youtube:playlist-imports:v1', '[]')").unwrap();
    let given = settings(&[("player:repeat", "all"), ("stats:period", "year"), ("listenbrainz:token", "from-the-file")]);
    restore(&database, &Tables::empty(), &given, Mode::Merge, false).unwrap();
    assert_eq!(all_settings(&database), settings(&[("player:repeat", "one"), ("stats:period", "year"), ("youtube:playlist-imports:v1", "[]")]));
}

#[test]
fn forgets_which_listens_were_sent_when_all_are_numbered_again() {
    for mode in [Mode::Merge, Mode::Replace] {
        let database = database();
        restore(&database, &tables(vec![("plays", vec![play("1", 10), play("2", 20)])]), &BTreeMap::new(), Mode::Replace, false).unwrap();
        database.execute_batch("INSERT INTO listenbrainz_listens (play_id, state, at) VALUES (1, 'sent', 5), (2, 'queued', 5)").unwrap();
        let again = tables(vec![("plays", vec![play("0", 1), play("1", 10), play("2", 20)])]);
        restore(&database, &again, &BTreeMap::new(), mode, false).unwrap();
        let left: i64 = database.query_row("SELECT count(*) FROM listenbrainz_listens", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "{mode:?}");
    }
}

#[test]
fn leaves_the_database_as_it_was_if_any_of_it_cannot_be_written() {
    let mut database = database();
    restore(&database, &everything(), &settings(&[("player:repeat", "all")]), Mode::Replace, false).unwrap();
    // The last table but three, with a row the schema will refuse.
    let broken = tables(vec![
        ("plays", vec![play("5", 99)]),
        ("playlist_tracks", vec![row("playlist_tracks", json!({ "playlist_id": 1, "track_id": null, "position": 0, "added_at": 1 }))]),
    ]);
    let transaction = database.transaction().unwrap();
    assert!(restore(&transaction, &broken, &settings(&[("player:repeat", "off")]), Mode::Replace, false).is_err());
    drop(transaction);
    assert_eq!(read_tables(&database).unwrap(), everything());
    assert_eq!(read_settings(&database).unwrap(), settings(&[("player:repeat", "all")]));
}

#[test]
fn merges_a_backup_into_the_database_it_came_from_without_changing_anything() {
    let database = database();
    restore(&database, &everything(), &BTreeMap::new(), Mode::Replace, false).unwrap();
    let merged = merge_tables(&read_tables(&database).unwrap(), &read_tables(&database).unwrap());
    restore(&database, &merged, &BTreeMap::new(), Mode::Merge, false).unwrap();
    assert_eq!(read_tables(&database).unwrap(), everything());
}

// The phone's own outputs.

/// A cell is what the phone wrote: the same text, the same number, or nothing.
fn same(cell: &Cell, wanted: &Value) -> bool {
    match (cell, wanted) {
        (Cell::Null, Value::Null) => true,
        (Cell::Text(text), Value::String(wanted)) => text == wanted,
        (Cell::Int(_) | Cell::Real(_), Value::Number(wanted)) => cell.number() == wanted.as_f64(),
        _ => false,
    }
}

pub(super) fn assert_tables(tables: &Tables, wanted: &Value, what: &str) {
    for (name, _) in TABLES {
        let rows = tables.of(name);
        let expected = wanted[name].as_array().unwrap();
        assert_eq!(rows.len(), expected.len(), "{what}: {name}");
        for (at, (row, expected)) in rows.iter().zip(expected).enumerate() {
            let expected = expected.as_object().unwrap();
            assert_eq!(row.cells.len(), expected.len(), "{what}: {name}[{at}]");
            for (column, cell) in &row.cells {
                assert!(same(cell, &expected[*column]), "{what}: {name}[{at}].{column}: {cell:?} where the phone has {}", expected[*column]);
            }
        }
    }
}

#[test]
fn imports_the_made_up_backup_as_the_phone_does() {
    let phone: Value = serde_json::from_str(include_str!("../../data/backup.json")).unwrap();
    for pair in phone["hashes"].as_array().unwrap() {
        assert_eq!(hash(pair[0].as_str().unwrap()), pair[1].as_str().unwrap());
    }

    let backup = parse_backup(&phone["document"].to_string()).unwrap();
    let phone_tracks = phone["tracks"].as_array().unwrap();
    assert_eq!(backup.tracks.len(), phone_tracks.len());
    for (track, wanted) in backup.tracks.iter().zip(phone_tracks) {
        let given = json!({ "id": track.id, "filename": track.filename, "folder": track.folder, "title": track.title, "artist": track.artist });
        for (key, value) in given.as_object().unwrap() {
            assert_eq!(value, &wanted[key], "{}.{key}", track.id);
        }
        assert_eq!(track.duration_sec, wanted["durationSec"].as_f64(), "{}", track.id);
    }
    let settings: serde_json::Map<String, Value> = backup.settings.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    assert_eq!(Value::Object(settings), phone["settings"]);

    let library: Vec<LocalTrack> = phone["library"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| LocalTrack {
            id: t["id"].as_str().unwrap().into(),
            filename: t["filename"].as_str().map(String::from),
            folder: t["folder"].as_str().map(String::from),
            title: t["title"].as_str().map(String::from),
            artist: t["artist"].as_str().map(String::from),
            duration_sec: t["durationSec"].as_f64().unwrap(),
        })
        .collect();
    let to = match_tracks(&backup.tracks, &library);
    let matched: serde_json::Map<String, Value> = to.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    assert_eq!(Value::Object(matched), phone["matched"]);

    let summary = summarise(&backup.tables, &to);
    let summed = json!({
        "songs": summary.songs, "found": summary.found, "listens": summary.listens, "lists": summary.lists,
        "tagged": summary.tagged, "lyrics": summary.lyrics, "followed": summary.followed,
    });
    assert_eq!(summed, phone["summary"]);

    let remapped = remap_tables(&backup.tables, &to, &backup.tracks, phone["home"].as_str().unwrap());
    assert_eq!(remapped.dropped as u64, phone["dropped"].as_u64().unwrap());
    assert_tables(&remapped.tables, &phone["remapped"], "remapped");

    let here = parse_backup(&phone["here"].to_string()).unwrap().tables;
    assert_tables(&merge_tables(&here, &remapped.tables), &phone["merged"], "merged");

    // Where tapes were left, as the backup is read (tapesOf) and under the ids here (remapPlaces).
    let place = |p: &super::format::BackupPlace| {
        json!({ "positionSec": p.position_sec, "durationSec": p.duration_sec, "at": p.at, "finished": p.finished })
    };
    let places = |all: &BTreeMap<String, super::format::BackupPlace>| -> Value {
        Value::Object(all.iter().map(|(id, p)| (id.clone(), place(p))).collect())
    };
    let tapes = backup.tapes.as_ref().unwrap();
    let theirs = &phone["tapes"];
    assert!(same_numbers(&places(&tapes.places), &theirs["places"]), "{:?}", tapes.places);
    assert_eq!(tapes.smart_rewind, theirs["smartRewind"].as_bool());
    let flags: serde_json::Map<String, Value> = tapes.flags.iter().map(|(name, on)| ((*name).to_string(), json!(on))).collect();
    assert_eq!(Value::Object(flags), theirs["flags"]);
    assert!(same_numbers(&places(&super::apply::remap_places(&tapes.places, &to)), &phone["tapePlaces"]));
}

/// Two JSON values the same, numbers by their value: the desktop writes 30 as 30.0.
pub(super) fn same_numbers(ours: &Value, theirs: &Value) -> bool {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same_numbers(v, w))),
        _ => ours == theirs,
    }
}

// The folding the matching does, and the line said afterwards.

#[test]
fn folds_as_javascript_does() {
    assert_eq!(fold(Some("  ﬁne\u{feff}")), "fine");
    assert_eq!(fold(Some("ＦＵＬＬ")), "full");
    assert_eq!(fold(Some("İz")), "i\u{307}z");
    assert_eq!(fold(Some("\u{85}x")), "\u{85}x", "JavaScript does not trim the next-line character");
    assert_eq!(fold(None), "");
}

#[test]
fn says_what_came_in() {
    let summary = Summary { songs: 1453, found: 901, listens: 1623, lists: 12, ..Summary::default() };
    assert_eq!(
        told(&Outcome { summary: summary.clone(), mode: Mode::Replace }),
        "Imported: 1,623 listens, 12 lists. 901 of 1,453 songs in it are in your library."
    );
    let one = Summary { songs: 1, found: 1, listens: 1, lists: 1, ..Summary::default() };
    assert_eq!(told(&Outcome { summary: one, mode: Mode::Merge }), "Imported: 1 listen, 1 list. 1 of 1 song in it is in your library.");
    crate::words::speak(crate::words::place_of("ru").unwrap());
    let summary = Summary { songs: 22, found: 21, listens: 5, lists: 2, ..Summary::default() };
    assert_eq!(
        told(&Outcome { summary, mode: Mode::Replace }),
        "Импорт завершён: 5 прослушиваний, 2 плейлиста. В твоей медиатеке есть 21 из 22 песен этой копии."
    );
    crate::words::speak(0);
}

// The whole import, through the archive.

/// Writes a backup archive as the phone's BackupArchive.write does, with something it must not
/// take beside it.
pub(super) fn archive(path: &std::path::Path, document: &str, pictures: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("jukebox-backup.json", options).unwrap();
    zip.write_all(document.as_bytes()).unwrap();
    for (name, bytes) in pictures {
        zip.start_file(format!("artwork/{name}"), options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.start_file("elsewhere/evil.jpg", options).unwrap();
    zip.write_all(b"no").unwrap();
    zip.finish().unwrap();
}

fn desktop_track(id: &str, filename: &str, title: &str, duration: f64) -> Track {
    Track {
        genre: None,
        id: id.into(),
        path: filename.into(),
        filename: filename.into(),
        folder: "Music/Jukebox/".into(),
        title: title.into(),
        artist: Some("Somebody".into()),
        album: None,
        album_artist: None,
        track: None,
        duration_sec: duration,
        size: 1,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    }
}

#[test]
fn imports_a_file_and_merges_it_again_without_adding_anything() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Jukebox-backup-2026-01-01.zip");
    let document = json!({
        "format": 1, "app": "1", "exportedAt": 1,
        "tracks": [
            { "id": "11", "filename": "a.mp3", "folder": "Music/Jukebox/", "title": "A", "artist": "Somebody", "durationSec": 100 },
            { "id": "12", "filename": "gone.mp3", "folder": null, "title": "Gone", "artist": null, "durationSec": null },
        ],
        "settings": { "player:repeat": "all", "library:root": "Music/There" },
        "tables": {
            "plays": [as_json(&play("11", 10)), as_json(&play("12", 20))],
            "track_metadata": [as_json(&details("11", "matched", 1, json!({ "artwork_url": format!("{HOME}cover.jpg") })))],
            "playlists": [as_json(&list(1, "Road", json!({ "cover_uri": format!("{HOME}road.jpg") })))],
            "playlist_tracks": [as_json(&entry(1, "11", 0)), as_json(&entry(1, "12", 1))],
        },
        "sound": {
            "transitions": { "enabled": true, "autoMs": 6000, "seekMs": 9000, "maxAutoMs": 8000 },
            "effects": { "crossfeed": 0.6, "voice": "swirl" },
            "equalizer": { "enabled": true, "parametric": { "bands": [{ "type": "peak", "frequencyHz": 160, "gainDb": -4, "q": 1 }] } },
            "loudness": { "enabled": true },
        },
        "tapes": {
            "places": {
                "11": { "positionSec": 61.5, "durationSec": 100, "at": 500, "finished": false },
                "12": { "positionSec": 5, "durationSec": 9, "at": 9, "finished": true },
            },
            "smartRewind": false,
            "flags": { "skipSilence": true },
        },
    });
    archive(&file, &document.to_string(), &[("cover.jpg", b"jpeg"), ("road.jpg", b"jpeg"), ("unused.jpg", b"jpeg"), ("../up.jpg", b"no")]);
    let library = [desktop_track("desktop:1", "a.mp3", "A", 100.5)];
    let artwork = folder.path().join("album-artwork");
    let staging = folder.path().join("cache").join("backup-import");
    let transitions = folder.path().join("transitions.json");
    let kept_files = Kept {
        transitions: transitions.clone(),
        tape_places: Some(folder.path().join("tape-places.json")),
        tape_settings: folder.path().join("tapes.json"),
    };
    let mut shared = Connection::open(folder.path().join("jukebox.db")).unwrap();
    crate::db::migrate(&shared).unwrap();

    let first = import(&file, &mut shared, &library, &artwork, &staging, &kept_files).unwrap();
    assert_eq!(first.mode, Mode::Replace);
    assert_eq!((first.summary.songs, first.summary.found, first.summary.listens), (2, 1, 2));
    let tables = read_tables(&shared).unwrap();
    let plays: Vec<_> = tables.of("plays").iter().map(|r| r.text("track_id").unwrap().to_string()).collect();
    assert_eq!(plays[0], "desktop:1");
    assert!(plays[1].starts_with("absent:"));
    let home = artwork_home(&artwork);
    assert!(home.starts_with("file:///") && home.ends_with("/album-artwork/"));
    assert_eq!(tables.of("track_metadata")[0].text("artwork_url").unwrap(), format!("{home}cover.jpg"));
    assert_eq!(tables.of("playlist_tracks").len(), 1, "the place of a song not here is left out");
    let mut kept: Vec<_> = std::fs::read_dir(&artwork).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    kept.sort();
    assert_eq!(kept, ["cover.jpg", "road.jpg"], "only the pictures the tables point at, under their own names");
    assert!(!staging.exists());
    assert_eq!(all_settings(&shared), settings(&[("player:repeat", "all")]));
    let kept = Transitions::read(&transitions);
    assert_eq!((kept.enabled, kept.auto_ms, kept.seek_ms, kept.manual_ms), (true, 6000, 1000, 0), "the crossfade as the phone had it, held inside its ceilings");
    std::fs::remove_file(&transitions).unwrap();
    // The rest of the sound beside it, as the phone's writeSound puts it back (shaping.rs).
    let effects = crate::audio::effects::Effects::load(&folder.path().join("audio-effects.json"));
    assert_eq!((effects.crossfeed, effects.voice.as_str(), effects.voice_mix), (0.6, "swirl", 0.9));
    let (tone, parametric) = crate::audio::shaping::read_equalizer(&folder.path().join("effects.json"));
    assert!(tone.enabled);
    assert_eq!(parametric.bands, crate::audio::equalizer::built_in()[2].bands, "Less boom");
    assert!(crate::audio::loudness::enabled(&folder.path().join("loudness.json")));
    for name in ["audio-effects.json", "effects.json", "loudness.json"] {
        std::fs::remove_file(folder.path().join(name)).unwrap();
    }
    // Where the tape was left, under its id here; the one whose song is not here left out; the
    // switches with a backup that replaces.
    let tape = crate::tapes::places::TapePlace { position_ms: 61_500, duration_ms: 100_000, at: 500, finished: false };
    let places = crate::tapes::places::Places::open(kept_files.tape_places.as_ref().unwrap());
    assert_eq!((places.get("desktop:1"), places.all().len()), (Some(tape), 1));
    assert!(!crate::tapes::places::smart_rewind_at(&kept_files.tape_settings));
    // A place here later than the backup's is kept through a merge, and the switches are left.
    let later = crate::tapes::places::TapePlace { at: 900, ..tape };
    crate::tapes::places::Places::open(kept_files.tape_places.as_ref().unwrap()).put("desktop:1", Some(later));
    std::fs::remove_file(&kept_files.tape_settings).unwrap();

    let second = import(&file, &mut shared, &library, &artwork, &staging, &kept_files).unwrap();
    assert_eq!(second.mode, Mode::Merge);
    assert_eq!(read_tables(&shared).unwrap(), tables, "the same backup twice is the same as once");
    assert!(!transitions.exists(), "a merge leaves the sound as it is here, as the phone's does");
    assert!(!folder.path().join("effects.json").exists() && !folder.path().join("loudness.json").exists());
    let places = crate::tapes::places::Places::open(kept_files.tape_places.as_ref().unwrap());
    assert_eq!(places.get("desktop:1"), Some(later), "the later of two places");
    assert!(!kept_files.tape_settings.exists(), "a merge leaves the tapes' switches as they are here");

    let refused = import(&folder.path().join("missing.zip"), &mut shared, &library, &artwork, &staging, &kept_files).unwrap_err();
    assert_eq!(refused, Refused::Unread(archive::not_opened()));
    std::fs::write(folder.path().join("text.zip"), "not a zip").unwrap();
    let refused = import(&folder.path().join("text.zip"), &mut shared, &library, &artwork, &staging, &kept_files).unwrap_err();
    assert_eq!(refused, Refused::Unread(format::not_a_backup()));
}

/// A real backup of one's own brought into a database of its own, beside a library read from the music
/// folder into a cache of its own: only counts are printed, never what it holds.
#[test]
#[ignore = "reads a real backup and music"]
fn imports_the_phones_real_backup() {
    let file = places::home().join(".local/share/jukebox-dev/backups/Jukebox-backup-2026-11-21.zip");
    let data = tempfile::tempdir().unwrap();
    let mut shared = db::open(&data.path().join("jukebox.db")).unwrap();
    let mut cache = library::Cache::open(&data.path().join("cache").join("library.db")).unwrap();
    let began = std::time::Instant::now();
    crate::scan::scan(&places::home().join("Music/Jukebox"), &places::home(), &shared, &mut cache).unwrap();
    let tracks = cache.tracks().unwrap();
    println!("library: {} songs read in {:.1} s", tracks.len(), began.elapsed().as_secs_f64());

    let began = std::time::Instant::now();
    let artwork = data.path().join("album-artwork");
    let staging = data.path().join("cache").join("backup-import");
    let kept = Kept {
        transitions: data.path().join("transitions.json"),
        tape_places: Some(data.path().join("tape-places.json")),
        tape_settings: data.path().join("tapes.json"),
    };
    let outcome = import(&file, &mut shared, &tracks, &artwork, &staging, &kept).unwrap();
    let Summary { songs, found, listens, lists, tagged, lyrics, followed } = outcome.summary;
    println!("imported in {:.1} s as {:?}", began.elapsed().as_secs_f64(), outcome.mode);
    println!("songs in it {songs}: {found} matched, {} absent", songs - found);
    println!("listens {listens}, lists {lists}, tagged {tagged}, with lyrics {lyrics}, shows {followed}");
    let count = |sql: &str| -> i64 { shared.query_row(sql, [], |r| r.get(0)).unwrap() };
    println!(
        "in the database: plays {} ({} under desktop ids, {} absent), skips {}, lists {}, list entries {}, tags {}, settings {}",
        count("SELECT count(*) FROM plays"),
        count("SELECT count(*) FROM plays WHERE track_id LIKE 'desktop:%'"),
        count("SELECT count(*) FROM plays WHERE track_id LIKE 'absent:%'"),
        count("SELECT count(*) FROM skips"),
        count("SELECT count(*) FROM playlists"),
        count("SELECT count(*) FROM playlist_tracks"),
        count("SELECT count(*) FROM track_tags"),
        count("SELECT count(*) FROM settings"),
    );
    println!("covers kept: {}", std::fs::read_dir(&artwork).map_or(0, |d| d.count()));
    println!("tape places kept: {}", crate::tapes::places::Places::open(kept.tape_places.as_ref().unwrap()).all().len());

    let before = read_tables(&shared).unwrap();
    let again = import(&file, &mut shared, &tracks, &artwork, &staging, &kept).unwrap();
    assert_eq!(again.mode, Mode::Merge);
    assert_eq!(read_tables(&shared).unwrap(), before, "a second import changes nothing");
    println!("imported again: nothing changed");
}

//! Turning what a backup says into what the database should hold (apply.ts on the phone): two
//! steps, both arithmetic on rows with no database in sight. First the backup is re-addressed,
//! every song id in it replaced by the id that song has here; then, if something is here
//! already, the two are merged by rules that say which of two versions of the same thing is kept.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::format::{BackupPlace, BackupTrack, Cell, Row, TABLES, Tables};
use super::fold;

/// A cell folded as the phone folds one: text only, anything else nothing.
fn fold_cell(cell: &Cell) -> String {
    cell.text().map_or_else(String::new, |text| fold(Some(text)))
}

/// FNV-1a over the UTF-16 units of [value], as eight hex digits (hash): enough to give the same
/// song the same name twice.
pub fn hash(value: &str) -> String {
    format!("{:08x}", crate::db::fnv1a(value))
}

/// `file://…/album-artwork/<name>`, JavaScript's `.` being anything but a line's end.
static ARTWORK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^file://[^\n\r\u{2028}\u{2029}]*/album-artwork/([A-Za-z0-9._-]{1,160})$").expect("the artwork's name")
});

/// The file name of a picture kept in the app's own artwork folder, or nothing (artworkName).
/// Only a bare name is ever taken from a backup: following a path out of a file somebody handed
/// over is how an import ends up reading whatever it is pointed at.
pub fn artwork_name(uri: &Cell) -> Option<String> {
    let name = ARTWORK.captures(uri.text()?)?.get(1)?.as_str();
    (!name.starts_with('.')).then(|| name.to_string())
}

/// Where a picture is here (picture): one of the app's own becomes the same name in this
/// computer's artwork folder, one on the web is kept if asked for securely, anything else dropped.
fn picture(uri: &Cell, artwork_home: &str) -> Cell {
    if let Some(name) = artwork_name(uri) {
        return Cell::Text(format!("{artwork_home}{name}"));
    }
    match uri.text() {
        Some(web) if web.starts_with("https://") => Cell::Text(web.into()),
        _ => Cell::Null,
    }
}

/// Every song id the tables mention (referencedIds), each once, in the order the phone's Set
/// holds them: the tables in the format's order, a row's song before its list's cover. The order
/// is the order an export describes them in.
pub fn referenced_ids(tables: &Tables) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for (name, _) in TABLES {
        for row in tables.of(name) {
            for column in ["track_id", "cover_track_id"] {
                if let Some(id) = row.text(column)
                    && seen.insert(id)
                {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// The names of every picture of the app's own that the tables point at, sorted
/// (referencedArtwork).
pub fn referenced_artwork(tables: &Tables) -> Vec<String> {
    let mut names = BTreeSet::new();
    for row in tables.of("track_metadata") {
        names.extend(artwork_name(row.get("artwork_url")));
    }
    for row in tables.of("playlists") {
        names.extend(artwork_name(row.get("cover_uri")));
    }
    names.into_iter().collect()
}

pub struct Remapped {
    pub tables: Tables,
    /// Rows left out because their song is not here.
    pub dropped: usize,
}

static ABSENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^absent:[0-9a-f]{8}$").expect("an absent id"));

/// The made-up ids of songs that are not here: one for each song the backup tells apart, the
/// same every time that song comes up, and never the backup's own number (absent in remapTables).
struct Absent<'a> {
    described: HashMap<&'a str, &'a BackupTrack>,
    made: HashMap<String, String>,
    owner: HashMap<String, String>,
}

impl Absent<'_> {
    fn id(&mut self, id: &str, row: &Row) -> String {
        if let Some(already) = self.made.get(id) {
            return already.clone();
        }
        let track = self.described.get(id);
        // `track?.filename ?? row.filename`: the description's, or the row's where it has none.
        let either = |of_track: Option<&Option<String>>, column: &str| -> String {
            match of_track.and_then(Option::as_ref) {
                Some(text) => fold(Some(text)),
                None => fold_cell(row.get(column)),
            }
        };
        let name = either(track.map(|t| &t.filename), "filename");
        let song = format!(
            "{}\u{0}{}",
            either(track.map(|t| &t.title), "title"),
            either(track.map(|t| &t.artist), "artist")
        );
        let tries = [
            // A song that was not there when the backup was made already has an id of this
            // kind, and keeps it.
            ABSENT.is_match(id).then(|| id.to_string()),
            Some(format!("absent:{}", hash(if name.is_empty() { &song } else { &name }))),
            Some(format!("absent:{}", hash(&format!("{name}\u{0}{song}")))),
        ];
        let mut salt = 0usize;
        loop {
            // As the phone writes it: `tries[salt] ?? <salted>`, where a first try of nothing is
            // the salted one too.
            let next = tries
                .get(salt)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("absent:{}", hash(&format!("{name}\u{0}{song}\u{0}{id}\u{0}{salt}"))));
            salt += 1;
            if self.owner.get(&next).is_some_and(|owner| owner != id) {
                continue;
            }
            self.owner.insert(next.clone(), id.to_string());
            self.made.insert(id.to_string(), next.clone());
            return next;
        }
    }
}

/// The backup's tables with every song id replaced by the one it has here (remapTables). A
/// listen to a song not here is kept, under a made-up `absent:` id; everything else said about
/// such a song is dropped, as there is nowhere to put it.
pub fn remap_tables(tables: &Tables, to: &HashMap<String, String>, tracks: &[BackupTrack], artwork_home: &str) -> Remapped {
    let mut absent = Absent {
        described: tracks.iter().map(|track| (track.id.as_str(), track)).collect(),
        made: HashMap::new(),
        owner: HashMap::new(),
    };
    let mut out = Tables::empty();
    // Catalogue recording ids are portable; no device track id needs remapping.
    *out.of_mut("discover_exclusions") = tables.of("discover_exclusions").clone();
    let mut dropped = 0;

    for name in ["plays", "skips"] {
        for row in tables.of(name) {
            let id = row.text("track_id").unwrap_or_default();
            let here = to.get(id).cloned().unwrap_or_else(|| absent.id(id, row));
            out.of_mut(name).push(row.with("track_id", Cell::Text(here)));
        }
    }

    // A followed show is nobody's song: it comes as it is.
    *out.of_mut("podcasts") = tables.of("podcasts").clone();

    // What is set aside: a record, an artist, a folder or a tag as it is, a song under its id here.
    for row in tables.of("set_aside") {
        if row.text("kind") != Some("track") {
            out.of_mut("set_aside").push(row.clone());
            continue;
        }
        match row.text("key").and_then(|key| to.get(key)) {
            Some(id) => out.of_mut("set_aside").push(row.with("key", Cell::Text(id.clone()))),
            None => dropped += 1,
        }
    }

    for name in ["track_metadata", "track_tags", "track_lyrics", "lyric_translations", "tape_marks", "song_trims"] {
        for row in tables.of(name) {
            let Some(id) = row.text("track_id").and_then(|id| to.get(id)) else {
                dropped += 1;
                continue;
            };
            let mut moved = row.with("track_id", Cell::Text(id.clone()));
            if name == "track_metadata" {
                moved.set("artwork_url", picture(row.get("artwork_url"), artwork_home));
            }
            out.of_mut(name).push(moved);
        }
    }

    let mut lists: HashSet<String> = HashSet::new();
    for row in tables.of("playlists") {
        lists.insert(row.get("id").js());
        let cover = row.text("cover_track_id").and_then(|id| to.get(id)).map_or(Cell::Null, |id| Cell::Text(id.clone()));
        let mut moved = row.with("cover_track_id", cover);
        moved.set("cover_uri", picture(row.get("cover_uri"), artwork_home));
        out.of_mut("playlists").push(moved);
    }
    for row in tables.of("playlist_tracks") {
        let id = row.text("track_id").and_then(|id| to.get(id));
        match id {
            Some(id) if lists.contains(&row.get("playlist_id").js()) => {
                out.of_mut("playlist_tracks").push(row.with("track_id", Cell::Text(id.clone())));
            }
            _ => dropped += 1,
        }
    }

    Remapped { tables: consolidate(out), dropped }
}

fn number(row: &Row, column: &str) -> f64 {
    row.number(column).unwrap_or(f64::NAN)
}

/// How much a metadata row is to be believed: written by hand, found, or not found.
fn standing(row: &Row) -> u8 {
    match row.text("status") {
        Some("manual") => 2,
        Some("matched") => 1,
        _ => 0,
    }
}

/// Which of two rows about a song's details is kept (betterDetails): a hand over a catalogue,
/// a catalogue over nothing, then the newer, and on a dead heat the one here.
fn better_details<'a>(here: &'a Row, there: &'a Row) -> &'a Row {
    let (a, b) = (standing(here), standing(there));
    if a != b {
        return if b > a { there } else { here };
    }
    if number(there, "fetched_at") > number(here, "fetched_at") { there } else { here }
}

fn has_words(row: &Row) -> bool {
    row.text("plain").is_some_and(|t| !t.is_empty()) || row.text("synced").is_some_and(|t| !t.is_empty())
}

/// The same for lyrics: corrected by hand, then having words, then newer (betterLyrics).
fn better_lyrics<'a>(here: &'a Row, there: &'a Row) -> &'a Row {
    let a = here.text("source") == Some("manual");
    let b = there.text("source") == Some("manual");
    if a != b {
        return if b { there } else { here };
    }
    if has_words(here) != has_words(there) {
        return if has_words(there) { there } else { here };
    }
    if number(there, "fetched_at") > number(here, "fetched_at") { there } else { here }
}

fn newer_translation<'a>(here: &'a Row, there: &'a Row) -> &'a Row {
    if number(there, "translated_at") > number(here, "translated_at") { there } else { here }
}

/// Of two songs put away from Discover, the one blocked, else the one with no end, else the later end.
fn longer_exclusion<'a>(a: &'a Row, b: &'a Row) -> &'a Row {
    if a.text("reason") == Some("blocked") {
        a
    } else if b.text("reason") == Some("blocked") {
        b
    } else if a.get("until_at").is_null() {
        a
    } else if b.get("until_at").is_null() {
        b
    } else if number(a, "until_at") >= number(b, "until_at") {
        a
    } else {
        b
    }
}

fn first<'a>(mine: &'a Row, _: &'a Row) -> &'a Row {
    mine
}

/// Rows that are one thing each, with a rule for which of two is kept (oneOfEach): in the order
/// each thing first came, as a JavaScript Map keeps them.
fn one_of_each(here: &[Row], there: &[Row], key: impl Fn(&Row) -> String, better: for<'a> fn(&'a Row, &'a Row) -> &'a Row) -> Vec<Row> {
    let mut kept: Vec<Row> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for row in here.iter().chain(there) {
        match at.get(&key(row)) {
            Some(&i) => kept[i] = better(&kept[i], row).clone(),
            None => {
                at.insert(key(row), kept.len());
                kept.push(row.clone());
            }
        }
    }
    kept
}

/// Listens from both, a listen counted once (everyListen): by the moment it began and the name
/// it was written down under, never by the song's id, which is what an import changes. The
/// backup adds only as many listens at a moment as it has beyond what is here.
fn every_listen(here: &[Row], there: &[Row]) -> Vec<Row> {
    let key = |row: &Row| format!("{}\u{0}{}", row.get("started_at").js(), fold_cell(row.get("title")));
    let mut held: HashMap<String, usize> = HashMap::new();
    for row in here {
        *held.entry(key(row)).or_default() += 1;
    }
    let mut out: Vec<Row> = here.to_vec();
    for row in there {
        match held.get_mut(&key(row)) {
            Some(left) if *left > 0 => *left -= 1,
            _ => out.push(row.clone()),
        }
    }
    // Stable, so that what was here keeps its order among listens begun together.
    out.sort_by(|a, b| by_number(a, b, "started_at"));
    out
}

fn by_number(a: &Row, b: &Row, column: &str) -> Ordering {
    number(a, column).partial_cmp(&number(b, column)).unwrap_or(Ordering::Equal)
}

/// Rows grouped by [group] once each by [same], what is here first and in its order, each group
/// numbered again from the first position it used (everyTag, everyEntry).
fn pooled(here: &[Row], there: &[Row], group: &str, same: &str) -> Vec<Row> {
    let sorted = |rows: &[Row]| {
        let mut rows = rows.to_vec();
        rows.sort_by(|a, b| by_number(a, b, "position"));
        rows
    };
    let mut groups: Vec<Vec<Row>> = Vec::new();
    let mut group_at: HashMap<String, usize> = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    for row in sorted(here).into_iter().chain(sorted(there)) {
        let of = row.get(group).js();
        if !taken.insert(format!("{of}\u{0}{}", row.get(same).js())) {
            continue;
        }
        match group_at.get(&of) {
            Some(&i) => groups[i].push(row),
            None => {
                group_at.insert(of, groups.len());
                groups.push(vec![row]);
            }
        }
    }
    let mut out = Vec::new();
    for list in groups {
        // Numbered from the first position this group already used, so a list that counted
        // from nought goes on counting from nought.
        let first = list.iter().map(|row| number(row, "position")).fold(f64::INFINITY, f64::min);
        for (index, row) in list.into_iter().enumerate() {
            out.push(row.with("position", Cell::Int(first as i64 + index as i64)));
        }
    }
    out
}

/// The tables that are keyed by a song, merged (mergeKeyed). Lists are a separate matter.
fn merge_keyed(here: &Tables, there: &Tables) -> Tables {
    let both = |name: &str| (here.of(name).as_slice(), there.of(name).as_slice());
    let mut out = Tables::empty();
    let (a, b) = both("discover_exclusions");
    *out.of_mut("discover_exclusions") = one_of_each(a, b, |row| row.get("id").js(), longer_exclusion);
    let (a, b) = both("plays");
    *out.of_mut("plays") = every_listen(a, b);
    let (a, b) = both("skips");
    *out.of_mut("skips") = every_listen(a, b);
    let (a, b) = both("track_metadata");
    *out.of_mut("track_metadata") = one_of_each(a, b, |row| row.get("track_id").js(), better_details);
    let (a, b) = both("track_tags");
    *out.of_mut("track_tags") = pooled(a, b, "track_id", "tag");
    let (a, b) = both("track_lyrics");
    *out.of_mut("track_lyrics") = one_of_each(a, b, |row| row.get("track_id").js(), better_lyrics);
    let (a, b) = both("lyric_translations");
    *out.of_mut("lyric_translations") =
        one_of_each(a, b, |row| format!("{}\u{0}{}", row.get("track_id").js(), row.get("target").js()), newer_translation);
    // A show followed here keeps how it is fetched here.
    let (a, b) = both("podcasts");
    *out.of_mut("podcasts") = one_of_each(a, b, |row| row.get("feed_url").js(), first);
    // Set aside on either side is set aside: the same thing on both is one row, the one here.
    let (a, b) = both("set_aside");
    *out.of_mut("set_aside") = one_of_each(a, b, |row| format!("{}\u{0}{}", row.get("kind").js(), row.get("key").js()), first);
    // A song trimmed on both sides is played as it is here.
    let (a, b) = both("song_trims");
    *out.of_mut("song_trims") = one_of_each(a, b, |row| row.get("track_id").js(), first);
    // A mark is one place in one tape: the same place to the millisecond is one mark, its note
    // the one here; two marks a moment apart are two.
    let (a, b) = both("tape_marks");
    *out.of_mut("tape_marks") = one_of_each(
        a,
        b,
        |row| format!("{}\u{0}{}", row.get("track_id").js(), js_round(number(row, "position_sec") * 1000.)),
        first,
    );
    out
}

/// What is kept about each song when one song's things are moved onto another's (joinSongs):
/// the same rules as bringing a backup in, for the tables with a row or a set of rows to a song.
/// Listens do not clash and lists number their members across the whole list, so both are moved
/// where they are, by whoever is moving them.
pub fn join_songs(here: &Tables, there: &Tables) -> Tables {
    let mut out = merge_keyed(here, there);
    for name in ["plays", "skips", "discover_exclusions", "podcasts", "tape_marks", "song_trims"] {
        out.of_mut(name).clear();
    }
    out
}

/// Math.round: halves up, toward the larger.
fn js_round(value: f64) -> String {
    Cell::Real((value + 0.5).floor()).js()
}

/// One set of tables with nothing said twice (consolidate), needed after re-addressing: two
/// songs in a backup can turn out to be the same song here. The lists themselves are left as
/// they are: two lists with one name in one backup are two lists somebody made.
pub fn consolidate(tables: Tables) -> Tables {
    let mut out = merge_keyed(&Tables::empty(), &tables);
    *out.of_mut("playlists") = tables.of("playlists").clone();
    *out.of_mut("playlist_tracks") = pooled(&[], tables.of("playlist_tracks"), "playlist_id", "track_id");
    out
}

/// What the database holds after a backup is merged into it (mergeTables): listens added
/// together, the better of two kept for what there can be only one of, tags and list entries
/// pooled. A list in the backup is poured into the list here of the same name and kind (both
/// plain, following the same tag, or smart; favorites into favorites), at most one into each,
/// and is otherwise added under a free number.
pub fn merge_tables(here: &Tables, there: &Tables) -> Tables {
    let kind = |row: &Row| -> String {
        if row.text("kind") == Some("favorites") {
            return "favorites".into();
        }
        format!(
            "{}\u{0}{}\u{0}{}",
            fold_cell(row.get("name")),
            if row.get("tag").is_null() { String::new() } else { row.get("tag").js() },
            if row.text("kind") == Some("smart") { "smart" } else { "" }
        )
    };

    let mut lists: Vec<Row> = here.of("playlists").clone();
    let mut free: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, row) in lists.iter().enumerate() {
        free.entry(kind(row)).or_default().push(at);
    }

    let mut next = lists.iter().fold(0., |most: f64, row| most.max(number(row, "id"))) as i64 + 1;
    let mut becomes: HashMap<String, i64> = HashMap::new();
    let mut theirs = there.of("playlists").clone();
    theirs.sort_by(|a, b| by_number(a, b, "id"));
    for row in &theirs {
        let mine = free.get_mut(&kind(row)).and_then(|left| (!left.is_empty()).then(|| left.remove(0)));
        let Some(mine) = mine else {
            let id = next;
            next += 1;
            becomes.insert(row.get("id").js(), id);
            lists.push(row.with("id", Cell::Int(id)));
            continue;
        };
        let mine = &mut lists[mine];
        becomes.insert(row.get("id").js(), number(mine, "id") as i64);
        let updated = number(mine, "updated_at").max(number(row, "updated_at"));
        mine.set("updated_at", Cell::Int(updated as i64));
        // Used the later of the two times, where either knows; a list never used since is as
        // recent as its last change.
        if let Some(used) = row.number("used_at") {
            let here = mine.number("used_at").or(mine.number("updated_at")).unwrap_or(0.);
            mine.set("used_at", Cell::Int(here.max(used) as i64));
        }
        // Pinned where either had it pinned, from the earlier of the two times.
        if let Some(pinned) = row.number("pinned_at") {
            let at = match mine.number("pinned_at") {
                None => pinned,
                Some(here) => here.min(pinned),
            };
            mine.set("pinned_at", Cell::Int(at as i64));
        }
        // Where it came from, where only the backup knows; its place in an order of somebody's
        // own, where nothing here has one.
        if mine.get("origin").is_null() {
            mine.set("origin", row.get("origin").clone());
        }
        if mine.get("position").is_null() {
            mine.set("position", row.get("position").clone());
        }
        // A cover somebody chose here is not replaced by one chosen elsewhere.
        if mine.get("cover_uri").is_null() && mine.get("cover_track_id").is_null() {
            mine.set("cover_uri", row.get("cover_uri").clone());
            mine.set("cover_track_id", row.get("cover_track_id").clone());
        }
    }

    let entries: Vec<Row> = there
        .of("playlist_tracks")
        .iter()
        .filter_map(|row| becomes.get(&row.get("playlist_id").js()).map(|id| row.with("playlist_id", Cell::Int(*id))))
        .collect();

    // A list set aside there is set aside here under the number it has here, or not at all.
    let aside_there: Vec<Row> = there
        .of("set_aside")
        .iter()
        .filter_map(|row| {
            if row.text("kind") != Some("list") {
                return Some(row.clone());
            }
            let to = row.text("key").and_then(js_number_of).and_then(|n| becomes.get(&Cell::Real(n).js()));
            to.map(|to| row.with("key", Cell::Text(to.to_string())))
        })
        .collect();

    let mut there_aside = there.clone();
    *there_aside.of_mut("set_aside") = aside_there;
    let mut out = merge_keyed(here, &there_aside);
    *out.of_mut("playlists") = lists;
    *out.of_mut("playlist_tracks") = pooled(here.of("playlist_tracks"), &entries, "playlist_id", "track_id");
    out
}

/// JavaScript's Number() of a text: blank is nought, what does not read is nothing.
fn js_number_of(text: &str) -> Option<f64> {
    let trimmed = super::js_trim(text);
    if trimmed.is_empty() {
        return Some(0.);
    }
    trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// What a backup holds, for saying so (Summary).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub songs: usize,
    pub found: usize,
    pub listens: usize,
    pub lists: usize,
    pub tagged: usize,
    pub lyrics: usize,
    pub followed: usize,
}

pub fn summarise(tables: &Tables, to: &HashMap<String, String>) -> Summary {
    let ids = referenced_ids(tables);
    Summary {
        songs: ids.len(),
        found: ids.iter().filter(|id| to.contains_key(*id)).count(),
        listens: tables.of("plays").len(),
        lists: tables.of("playlists").len(),
        tagged: tables.of("track_tags").iter().map(|row| row.get("track_id").js()).collect::<HashSet<_>>().len(),
        lyrics: tables.of("track_lyrics").iter().filter(|row| has_words(row)).count(),
        followed: tables.of("podcasts").len(),
    }
}

/// Where tapes were left, under the ids their songs have here (remapPlaces). A place is a thing
/// said about a song, as a tag is: one whose song is not here is left out, and two of the
/// backup's that are one tape here keep the later.
pub fn remap_places(places: &BTreeMap<String, BackupPlace>, to: &HashMap<String, String>) -> BTreeMap<String, BackupPlace> {
    let mut out: BTreeMap<String, BackupPlace> = BTreeMap::new();
    for (id, place) in places {
        let Some(here) = to.get(id) else { continue };
        if out.get(here).is_none_or(|already| place.at > already.at) {
            out.insert(here.clone(), *place);
        }
    }
    out
}

//! What a backup is, and how one is read back in (src/lib/backup/format.ts on the phone).
//!
//! A backup is plain JSON, a table at a time: everything the phone has been told or has learned
//! that could not be worked out again. Nothing in the file is trusted to be the shape it should
//! be, so each row is rebuilt from the columns the format names, each value checked for its
//! kind, and a row that cannot be made whole is left out rather than guessed at.

use std::collections::BTreeMap;

use serde_json::Value;

/// Bumped on the phone when a backup written by a newer version could mislead an older one.
pub const BACKUP_FORMAT: f64 = 1.;

/// The name of the document inside the archive.
pub const BACKUP_FILE: &str = "jukebox-backup.json";

/// One value of a row, as JavaScript holds it: text, a number or nothing. Whole numbers and
/// others are kept apart for SQLite, and compared as the one kind of number JavaScript has.
#[derive(Debug, Clone)]
pub enum Cell {
    Null,
    Text(String),
    Int(i64),
    Real(f64),
}

impl PartialEq for Cell {
    fn eq(&self, other: &Cell) -> bool {
        match (self, other) {
            (Cell::Null, Cell::Null) => true,
            (Cell::Text(a), Cell::Text(b)) => a == b,
            _ => match (self.number(), other.number()) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
        }
    }
}

impl Cell {
    pub fn text(&self) -> Option<&str> {
        match self {
            Cell::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Cell::Int(n) => Some(*n as f64),
            Cell::Real(n) => Some(*n),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Cell::Null)
    }

    /// The cell as a JavaScript template writes it into a key (`${row.started_at}`).
    pub fn js(&self) -> String {
        match self {
            Cell::Null => "null".into(),
            Cell::Text(text) => text.clone(),
            Cell::Int(n) => n.to_string(),
            Cell::Real(n) => n.to_string(),
        }
    }
}

impl rusqlite::ToSql for Cell {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        use rusqlite::types::{ToSqlOutput, Value as Sql};
        Ok(match self {
            Cell::Null => ToSqlOutput::Owned(Sql::Null),
            Cell::Text(text) => ToSqlOutput::Borrowed(rusqlite::types::ValueRef::Text(text.as_bytes())),
            Cell::Int(n) => ToSqlOutput::Owned(Sql::Integer(*n)),
            Cell::Real(n) => ToSqlOutput::Owned(Sql::Real(*n)),
        })
    }
}

/// One row of a table: its columns in the format's order. Rows read from the database carry
/// the number SQLite gave them (`row_id`), which is not part of the row: a listen already here
/// is left under it when merging (restore() on the phone tells them by the object they are).
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<(&'static str, Cell)>,
    pub row_id: Option<i64>,
}

impl PartialEq for Row {
    fn eq(&self, other: &Row) -> bool {
        self.cells == other.cells
    }
}

static NULL: Cell = Cell::Null;

impl Row {
    /// The cell of [column], nothing where the row has no such column.
    pub fn get(&self, column: &str) -> &Cell {
        self.cells.iter().find(|(name, _)| *name == column).map_or(&NULL, |(_, cell)| cell)
    }

    pub fn text(&self, column: &str) -> Option<&str> {
        self.get(column).text()
    }

    pub fn number(&self, column: &str) -> Option<f64> {
        self.get(column).number()
    }

    /// The row with [column] set to [value] (`{ ...row, column: value }`).
    pub fn with(&self, column: &'static str, value: Cell) -> Row {
        let mut row = self.clone();
        row.set(column, value);
        row
    }

    pub fn set(&mut self, column: &'static str, value: Cell) {
        match self.cells.iter_mut().find(|(name, _)| *name == column) {
            Some((_, cell)) => *cell = value,
            None => self.cells.push((column, value)),
        }
    }
}

/// What a column holds: text, a whole number or a number, and whether the row is any use
/// without it (`!` on the phone).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    Int,
    Real,
}

pub struct Column {
    pub name: &'static str,
    pub kind: Kind,
    pub needed: bool,
}

const fn col(name: &'static str, kind: Kind, needed: bool) -> Column {
    Column { name, kind, needed }
}

use Kind::{Int as I, Real as R, Text as T};

/// The tables carried and the columns of each (TABLES), written out because this is the format:
/// a column added to the schema later is not thereby added to old backups. In the phone's
/// order, which is also the order they are written back in.
pub const TABLES: &[(&str, &[Column])] = &[
    (
        "discover_exclusions",
        &[
            col("id", T, true),
            col("song_key", T, true),
            col("title", T, true),
            col("artist", T, true),
            col("reason", T, true),
            col("until_at", I, false),
            col("created_at", I, false),
        ],
    ),
    (
        "plays",
        &[
            col("track_id", T, true),
            col("title", T, true),
            col("artist", T, false),
            col("filename", T, false),
            col("started_at", I, true),
            col("seconds_played", R, true),
            col("completed", I, true),
            col("source", T, false),
        ],
    ),
    (
        "skips",
        &[
            col("track_id", T, true),
            col("title", T, true),
            col("artist", T, false),
            col("started_at", I, true),
            col("seconds_played", R, true),
            col("duration_sec", R, true),
        ],
    ),
    (
        "track_metadata",
        &[
            col("track_id", T, true),
            col("status", T, true),
            col("source", T, false),
            col("title", T, false),
            col("artist", T, false),
            col("album", T, false),
            col("genre", T, false),
            col("year", I, false),
            col("artwork_url", T, false),
            col("fetched_at", I, true),
            col("track_number", I, false),
            col("disc_number", I, false),
            col("cover_searched_at", I, false),
            col("album_artist", T, false),
            col("cover_removed_at", I, false),
            col("latin_title", T, false),
            col("latin_artist", T, false),
            col("native_title", T, false),
            col("native_artist", T, false),
        ],
    ),
    ("track_tags", &[col("track_id", T, true), col("tag", T, true), col("position", I, true), col("source", T, true)]),
    (
        "track_lyrics",
        &[
            col("track_id", T, true),
            col("plain", T, false),
            col("synced", T, false),
            col("fetched_at", I, true),
            col("unreachable_at", I, false),
            col("source", T, false),
            col("offset_ms", I, true),
        ],
    ),
    (
        "lyric_translations",
        &[
            col("track_id", T, true),
            col("target", T, true),
            col("source", T, false),
            col("lines", T, true),
            col("translated_at", I, true),
        ],
    ),
    (
        "playlists",
        &[
            col("id", I, true),
            col("name", T, true),
            col("created_at", I, true),
            col("updated_at", I, true),
            col("cover_track_id", T, false),
            col("cover_uri", T, false),
            col("tag", T, false),
            col("kind", T, false),
            col("rules", T, false),
            col("used_at", I, false),
            col("pinned_at", I, false),
            col("origin", T, false),
            col("position", I, false),
        ],
    ),
    (
        "playlist_tracks",
        &[col("playlist_id", I, true), col("track_id", T, true), col("position", I, true), col("added_at", I, true)],
    ),
    (
        "podcasts",
        &[
            col("feed_url", T, true),
            col("title", T, true),
            col("author", T, false),
            col("image", T, false),
            col("summary", T, false),
            col("subscribed_at", I, true),
            col("checked_at", I, false),
            col("auto_download", I, true),
            col("keep", I, true),
            col("fetch_next", I, true),
            col("next_count", I, true),
            col("folder", T, false),
        ],
    ),
    (
        "tape_marks",
        &[col("track_id", T, true), col("position_sec", R, true), col("note", T, false), col("created_at", I, true)],
    ),
    ("set_aside", &[col("kind", T, true), col("key", T, true), col("added_at", I, true)]),
    // The part of a song that is played (src/trim); absent from a backup made before it.
    ("song_trims", &[col("track_id", T, true), col("from_ms", I, true), col("to_ms", I, false)]),
];

/// The columns of [table].
pub fn columns(table: &str) -> &'static [Column] {
    TABLES.iter().find(|(name, _)| *name == table).map(|(_, columns)| *columns).expect("a table of the format")
}

/// What a required column is given when a backup from before it existed lacks it (DEFAULTS).
fn default_of(table: &str, column: &str) -> Option<i64> {
    match (table, column) {
        ("track_lyrics", "offset_ms") => Some(0),
        ("podcasts", "auto_download") => Some(1),
        ("podcasts", "keep") => Some(3),
        ("podcasts", "fetch_next") => Some(0),
        ("podcasts", "next_count") => Some(3),
        _ => None,
    }
}

/// Every table of the format and its rows, in the format's order.
#[derive(Debug, Clone, PartialEq)]
pub struct Tables(pub BTreeMap<&'static str, Vec<Row>>);

impl Tables {
    pub fn empty() -> Tables {
        Tables(TABLES.iter().map(|(name, _)| (*name, Vec::new())).collect())
    }

    pub fn of(&self, table: &str) -> &Vec<Row> {
        self.0.get(table).expect("a table of the format")
    }

    pub fn of_mut(&mut self, table: &str) -> &mut Vec<Row> {
        self.0.get_mut(table).expect("a table of the format")
    }

    /// [table] set to [rows], for building tables in tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn with(mut self, table: &str, rows: Vec<Row>) -> Tables {
        *self.of_mut(table) = rows;
        self
    }
}

/// Settings that describe the phone rather than the person using it, and so stay behind
/// (carried): the library folder, YouTube's record of downloaded lists, the ListenBrainz
/// connection (its token is a password in all but name), and the phone's own logs and grants.
pub fn carried(key: &str) -> bool {
    key != "library:root"
        && !key.starts_with("youtube:")
        && !key.starts_with("listenbrainz:")
        && !PHONE_SUPPORT_KEYS.contains(&key)
}

/// PHONE_SUPPORT_KEYS, spelt out as the phone spells them.
const PHONE_SUPPORT_KEYS: &[&str] = &[
    "support:errors",
    "support:updateKnown",
    "lyrics:folders",
    "player:autoplay:queued",
    "ui:setup",
    "library:rightDownloads",
    "discover:wrongMended",
    "backup:auto",
    "backup:folder",
    "backup:last",
    "backup:trouble",
];

/// Settings a backup that replaces everything still leaves alone (staysThroughReplace): where
/// the music is, the account connected, the logs.
pub fn stays_through_replace(key: &str) -> bool {
    key == "library:root" || key.starts_with("listenbrainz:") || PHONE_SUPPORT_KEYS.contains(&key)
}

/// Enough about a song to find it again somewhere its id means nothing (BackupTrack).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BackupTrack {
    pub id: String,
    pub filename: Option<String>,
    pub folder: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration_sec: Option<f64>,
}

/// A backup as it is read (Backup), with of what the phone's player keeps for itself only how
/// one song gives way to the next: its effects, equalizer and loudness and where tapes were
/// left wait until the desktop's player has them.
#[derive(Debug, Clone)]
pub struct Backup {
    /// The version of the app that wrote it, for a person reading the file.
    pub app: String,
    pub exported_at: f64,
    pub tracks: Vec<BackupTrack>,
    pub settings: BTreeMap<String, String>,
    pub tables: Tables,
    /// sound.transitions, as the phone's player wrote it, when it is a document at all.
    pub transitions: Option<Value>,
    /// The rest of sound (effects, equalizer, loudness), as the phone's player wrote it.
    pub sound: Value,
    /// What the phone's player keeps of tapes, where the backup has it.
    pub tapes: Option<BackupTapes>,
}

/// Where a tape was left, as the backup says it (TapePlace): seconds, and when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackupPlace {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub at: f64,
    pub finished: bool,
}

/// What the player keeps of tapes rather than the database (BackupTapes): where each was left,
/// by the song's id, and its switches.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BackupTapes {
    pub places: BTreeMap<String, BackupPlace>,
    pub smart_rewind: Option<bool>,
    /// skipSilence, voiceClarity, skipSponsors, those the backup gives.
    pub flags: Vec<(&'static str, bool)>,
}

/// The tapes' switches a backup carries (FLAGS).
const TAPE_FLAGS: [&str; 3] = ["skipSilence", "voiceClarity", "skipSponsors"];

/// A backup's tapes, each place checked as a row is; nothing where it holds none (tapesOf).
fn tapes_of(raw: Option<&Value>) -> Option<BackupTapes> {
    let source = raw?.as_object()?;
    let mut tapes = BackupTapes::default();
    for (id, each) in source.get("places").and_then(Value::as_object).into_iter().flatten() {
        let Some(place) = each.as_object().filter(|_| !id.is_empty()) else { continue };
        let (Some(position_sec), Some(duration_sec), Some(at)) =
            (number(place.get("positionSec")), number(place.get("durationSec")), number(place.get("at")))
        else {
            continue;
        };
        if position_sec < 0. || duration_sec < 0. {
            continue;
        }
        let finished = place.get("finished") == Some(&Value::Bool(true));
        tapes.places.insert(id.clone(), BackupPlace { position_sec, duration_sec, at, finished });
    }
    tapes.smart_rewind = source.get("smartRewind").and_then(Value::as_bool);
    if let Some(flags) = source.get("flags").and_then(Value::as_object) {
        tapes.flags = TAPE_FLAGS.into_iter().filter_map(|name| Some((name, flags.get(name)?.as_bool()?))).collect();
    }
    Some(tapes)
}

/// A backup that will not be read, with the reason in words a person can use.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupError(pub String);

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackupError {}

/// The phone's backup.notABackup, in the language in use.
pub fn not_a_backup() -> String {
    crate::words::part::<super::Said>("backup").not_a_backup.clone()
}

/// The phone's backup.newer, in the language in use.
fn newer() -> String {
    crate::words::part::<super::Said>("backup").newer.clone()
}

/// Text, or a number read as text, as the phone's `text` takes them.
fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(js_number(number)),
        _ => None,
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite())
}

/// A number as JavaScript's String() writes it: whole ones without a point.
fn js_number(number: &serde_json::Number) -> String {
    match number.as_i64() {
        Some(whole) => whole.to_string(),
        None => number.as_f64().map_or_else(|| number.to_string(), |n| n.to_string()),
    }
}

/// One row, with only the columns the format names and each of the right kind, or nothing if
/// something it cannot do without is missing (cleanRow).
fn clean_row(table: &str, raw: &Value) -> Option<Row> {
    let source = raw.as_object()?;
    let mut row = Row::default();
    for column in columns(table) {
        let given = source.get(column.name);
        let mut value = match column.kind {
            Kind::Text => text(given).map_or(Cell::Null, Cell::Text),
            Kind::Int => number(given).map_or(Cell::Null, |n| Cell::Int(n.trunc() as i64)),
            Kind::Real => number(given).map_or(Cell::Null, Cell::Real),
        };
        if value.is_null()
            && let Some(default) = default_of(table, column.name)
        {
            value = Cell::Int(default);
        }
        if value.is_null() && column.needed {
            return None;
        }
        row.cells.push((column.name, value));
    }
    Some(row)
}

/// A backup, from the text of one (parseBackup). Unknown tables and columns are ignored, which
/// is what lets a later version add some without breaking this one.
pub fn parse_backup(json: &str) -> Result<Backup, BackupError> {
    let refused = || BackupError(not_a_backup());
    let raw: Value = serde_json::from_str(json).map_err(|_| refused())?;
    let source = raw.as_object().ok_or_else(refused)?;
    let format = number(source.get("format"));
    let given = source.get("tables").filter(|t| t.is_object() || t.is_array());
    let (Some(format), Some(given)) = (format, given) else { return Err(refused()) };
    if format > BACKUP_FORMAT {
        return Err(BackupError(newer()));
    }

    let mut tables = Tables::empty();
    for (name, _) in TABLES {
        let Some(rows) = given.get(name).and_then(Value::as_array) else { continue };
        tables.of_mut(name).extend(rows.iter().filter_map(|each| clean_row(name, each)));
    }

    let mut tracks = Vec::new();
    for each in source.get("tracks").and_then(Value::as_array).into_iter().flatten() {
        let Some(track) = each.as_object() else { continue };
        let Some(id) = text(track.get("id")).filter(|id| !id.is_empty()) else { continue };
        tracks.push(BackupTrack {
            id,
            filename: text(track.get("filename")),
            folder: text(track.get("folder")),
            title: text(track.get("title")),
            artist: text(track.get("artist")),
            duration_sec: number(track.get("durationSec")),
        });
    }

    let mut settings = BTreeMap::new();
    if let Some(given) = source.get("settings").and_then(Value::as_object) {
        for (key, value) in given {
            if let Value::String(value) = value
                && carried(key)
            {
                settings.insert(key.clone(), value.clone());
            }
        }
    }

    Ok(Backup {
        app: text(source.get("app")).unwrap_or_default(),
        exported_at: number(source.get("exportedAt")).unwrap_or(0.),
        tracks,
        settings,
        tables,
        transitions: source.get("sound").and_then(|sound| sound.get("transitions")).filter(|t| t.is_object()).cloned(),
        sound: source.get("sound").filter(|sound| sound.is_object()).cloned().unwrap_or(Value::Null),
        tapes: tapes_of(source.get("tapes")),
    })
}

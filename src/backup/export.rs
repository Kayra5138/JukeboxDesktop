//! Taking everything out (gather and exportBackup in src/lib/backup/index.ts on the phone, the zip
//! as BackupArchive.write packs it): the tables, the settings that travel, the sound as the
//! player's own files keep it, where tapes were left, and every song the tables mention described
//! by its file, its name and its length, which is the only thing that finds it again where its
//! id means nothing. What the desktop writes is what the phone writes, so either app brings in
//! the other's backup with the import it already has; the phone's own gather, run on made-up data
//! (data/backup-export.json), is what this is held to.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::Kept;
use super::apply::{referenced_artwork, referenced_ids};
use super::archive::{PICTURES, safe_name};
use super::format::{BACKUP_FILE, BACKUP_FORMAT, Cell, Row, TABLES, Tables};
use super::store::{read_settings, read_tables};
use crate::audio::effects::Effects;
use crate::audio::shaping;
use crate::audio::transitions::Transitions;
use crate::library::Track;
use crate::places;

/// Who wrote it, for a person reading the file and for the phone's question before an import,
/// which says it after "by Jukebox" (backup.made): Jukebox Desktop and its version.
pub fn app() -> String {
    format!("Desktop {}", env!("CARGO_PKG_VERSION"))
}

/// A name with the day in it, so two backups in one folder can be told apart (fileName): the
/// phone's, the day where the computer is.
pub fn file_name(exported_at: i64) -> String {
    use chrono::TimeZone;
    let day = chrono::Local.timestamp_millis_opt(exported_at).single().unwrap_or_else(chrono::Local::now);
    format!("Jukebox-backup-{}.zip", day.format("%Y-%m-%d"))
}

/// A number as JavaScript writes one into JSON: a whole one without a point. The phone's backup
/// says 120 where the desktop's numbers would say 120.0; both read the same, and the file reads
/// the same as the phone's to a person comparing them.
fn js_number(value: f64) -> Value {
    if value.fract() == 0. && value.abs() < 9_007_199_254_740_992. {
        Value::from(value as i64)
    } else {
        serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
    }
}

/// [value] with its numbers written as JavaScript writes them.
fn as_javascript(value: Value) -> Value {
    match value {
        Value::Number(number) if !number.is_i64() && !number.is_u64() => number.as_f64().map_or(Value::Null, js_number),
        Value::Array(all) => Value::Array(all.into_iter().map(as_javascript).collect()),
        Value::Object(all) => Value::Object(all.into_iter().map(|(key, inner)| (key, as_javascript(inner))).collect()),
        other => other,
    }
}

fn cell_json(cell: &Cell) -> Value {
    match cell {
        Cell::Null => Value::Null,
        Cell::Text(text) => Value::String(text.clone()),
        Cell::Int(whole) => Value::from(*whole),
        Cell::Real(number) => js_number(*number),
    }
}

/// A row as the phone's database hands it over: its columns in the format's order.
fn row_json(row: &Row) -> Value {
    Value::Object(row.cells.iter().map(|(column, cell)| ((*column).to_string(), cell_json(cell))).collect())
}

fn tables_json(tables: &Tables) -> Value {
    Value::Object(TABLES.iter().map(|(name, _)| ((*name).to_string(), Value::Array(tables.of(name).iter().map(row_json).collect()))).collect())
}

fn text_of(cell: Option<&Cell>) -> Value {
    cell.and_then(Cell::text).map_or(Value::Null, |text| Value::String(text.to_string()))
}

/// Every song the tables mention and every tape with a place, described (gather): one in the
/// library by what it is now; one gone since by the last time it was played, the last anybody
/// knew of it, with a length only if it was ever skipped, a skip being the one place a length is
/// written down.
fn describe(tables: &Tables, places: &BTreeMap<String, Value>, library: &[Track]) -> Vec<Value> {
    let library: HashMap<&str, &Track> = library.iter().map(|track| (track.id.as_str(), track)).collect();
    let mut last_heard: HashMap<String, &Row> = HashMap::new();
    for row in tables.of("plays") {
        if let Some(id) = row.text("track_id") {
            last_heard.insert(id.to_string(), row);
        }
    }
    let mut length_when_skipped: HashMap<String, f64> = HashMap::new();
    for row in tables.of("skips") {
        if let (Some(id), Some(length)) = (row.text("track_id"), row.number("duration_sec"))
            && length > 0.
        {
            length_when_skipped.insert(id.to_string(), length);
        }
    }

    let mut ids = referenced_ids(tables);
    for id in places.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids.into_iter()
        .map(|id| match library.get(id.as_str()) {
            Some(track) => json!({
                "id": id,
                "filename": track.filename,
                "folder": track.folder,
                "title": track.title,
                "artist": track.artist,
                "durationSec": js_number(track.duration_sec),
            }),
            None => {
                let heard = last_heard.get(&id);
                let cell = |column: &str| text_of(heard.map(|row| row.get(column)));
                json!({
                    "id": id,
                    "filename": cell("filename"),
                    "folder": null,
                    "title": cell("title"),
                    "artist": cell("artist"),
                    "durationSec": length_when_skipped.get(&id).map_or(Value::Null, |length| js_number(*length)),
                })
            }
        })
        .collect()
}

/// What the player keeps for itself, as the phone's readSound asks its player for it: the
/// effects, the crossfade without the ceilings the phone sends beside it, the loudness switch
/// alone (what each file measured is a fact about these copies), and the equalizer's switch,
/// tone, bands, preamp and kept curves.
fn read_sound(kept: &Kept) -> Value {
    let (tone, parametric) = shaping::read_equalizer(&kept.beside(places::EQUALIZER_FILE));
    let parametric = parametric.json();
    json!({
        "effects": Effects::load(&kept.beside(places::EFFECTS_FILE)).json(),
        "transitions": Transitions::read(&kept.transitions).json(),
        "loudness": { "enabled": crate::audio::loudness::enabled(&kept.beside(places::LOUDNESS_FILE)) },
        "equalizer": {
            "enabled": tone.enabled,
            "parametric": { "bands": parametric["bands"], "preampDb": parametric["preampDb"], "presets": parametric["presets"] },
            "bass": tone.bass,
            "virtualizer": tone.virtualizer,
            "loudness": tone.loudness,
        },
    })
}

/// Where each tape was left, by its song's id (getTapePlacesAsync): the app's own while it runs,
/// or the file [Kept] names.
fn read_places(kept: &Kept) -> BTreeMap<String, Value> {
    let all = match &kept.tape_places {
        Some(file) => crate::tapes::places::Places::open(file).all().clone(),
        None => crate::tapes::places::with(|places| places.all().clone()),
    };
    all.into_iter()
        .map(|(id, place)| {
            let place = json!({
                "positionSec": js_number(place.position_sec()),
                "durationSec": js_number(place.duration_sec()),
                "at": place.at,
                "finished": place.finished,
            });
            (id, place)
        })
        .collect()
}

/// The tapes' switches as the phone's readTapes gives them, each its default where never set
/// (FLAG_DEFAULTS, smartRewind).
fn read_switches(kept: &Kept) -> (bool, Value) {
    let at = |name, otherwise| crate::tapes::places::switch_at(&kept.tape_settings, name, otherwise);
    let flags = json!({ "skipSilence": at("skipSilence", false), "voiceClarity": at("voiceClarity", false), "skipSponsors": at("skipSponsors", true) });
    (at("smartRewind", true), flags)
}

/// Everything kept, as one backup (gather): read from [database], its songs described from
/// [library], the player's files and tapes from [kept]; made at [exported_at], in milliseconds.
pub fn gather(database: &Connection, library: &[Track], kept: &Kept, exported_at: i64) -> rusqlite::Result<(Value, Tables)> {
    let tables = read_tables(database)?;
    let settings = read_settings(database)?;
    let places = read_places(kept);
    let tracks = describe(&tables, &places, library);
    let (smart_rewind, flags) = read_switches(kept);
    let document = json!({
        "format": js_number(BACKUP_FORMAT),
        "app": app(),
        "exportedAt": exported_at,
        "tracks": tracks,
        "settings": settings,
        "sound": as_javascript(read_sound(kept)),
        "tapes": { "places": Value::Object(places.into_iter().collect::<Map<_, _>>()), "smartRewind": smart_rewind, "flags": flags },
        "tables": tables_json(&tables),
    });
    Ok((document, tables))
}

/// Writes [document] and whichever of [pictures] exist to a zip at [path] (BackupArchive.write):
/// the document first, then each picture once, under `artwork/` and its own bare name. Written
/// beside it and moved into place whole: a file with half a backup in it is worse than no file,
/// as it looks like one and would be found later by somebody who needed it.
pub fn write_archive(path: &Path, document: &str, pictures: &[PathBuf]) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = (|| -> std::io::Result<()> {
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&part)?));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(BACKUP_FILE, options)?;
        zip.write_all(document.as_bytes())?;
        let mut done = std::collections::HashSet::new();
        for picture in pictures {
            let Some(name) = picture.file_name().and_then(|name| name.to_str()) else { continue };
            if !safe_name(name) || !picture.is_file() || !done.insert(name.to_string()) {
                continue;
            }
            zip.start_file(format!("{PICTURES}{name}"), options)?;
            std::io::copy(&mut std::fs::File::open(picture)?, &mut zip)?;
        }
        zip.finish()?.into_inner().map_err(|error| error.into_error())?.sync_all()
    })();
    match written.and_then(|_| std::fs::rename(&part, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            Err(error)
        }
    }
}

/// Everything kept, written as a backup at [path] (exportBackup): the tables of [database], the
/// songs of [library], the player's files of [kept], the pictures the tables point at from
/// [artwork]. Answers the document written, for whoever wants to know what went out.
pub fn export(path: &Path, database: &Connection, library: &[Track], artwork: &Path, kept: &Kept, exported_at: i64) -> Result<Value, String> {
    let (document, tables) = gather(database, library, kept, exported_at).map_err(|error| error.to_string())?;
    let pictures: Vec<PathBuf> = referenced_artwork(&tables).iter().map(|name| artwork.join(name)).collect();
    write_archive(path, &document.to_string(), &pictures).map_err(|error| error.to_string())?;
    Ok(document)
}

/// [export] from the app's own places: the shared database, the library as its cache has it, the
/// pictures and the player's files beside the database.
pub fn export_from_places(path: &Path) -> Result<Value, String> {
    let database = crate::db::open(&places::database()).map_err(|error| error.to_string())?;
    database.busy_timeout(std::time::Duration::from_secs(30)).map_err(|error| error.to_string())?;
    let library = crate::library::Cache::open(&places::library_cache()).and_then(|cache| cache.tracks()).map_err(|error| error.to_string())?;
    export(path, &database, &library, &places::artwork(), &Kept::here(), chrono::Utc::now().timestamp_millis())
}

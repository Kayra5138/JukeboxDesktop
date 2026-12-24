//! What each file's gain turned out to be, kept so that it is found out once (LoudnessStore.kt):
//! one small JSON document beside the database, by the file's fingerprint, in the phone's short
//! names. Nothing in it is precious, but making it again is decoding a whole library.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value, json};

use super::FileGain;

/// A name for a file's bytes that changes when they do: where it is, its size and when it was
/// last written, in seconds (Measure.fingerprint for a file).
pub fn fingerprint(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}|{}|{modified}", path.display(), meta.len()))
}

pub fn to_json(gain: &FileGain) -> Value {
    let mut body = json!({ "t": gain.track_db });
    if let Some(p) = gain.track_peak {
        body["p"] = json!(p);
    }
    if let Some(a) = gain.album_db {
        body["a"] = json!(a);
    }
    if let Some(ap) = gain.album_peak {
        body["ap"] = json!(ap);
    }
    if gain.measured {
        body["m"] = json!(true);
    }
    body
}

pub fn from_json(body: &Value) -> Option<FileGain> {
    let number = |name: &str| body.get(name).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
    Some(FileGain {
        track_db: number("t")?,
        track_peak: number("p"),
        album_db: number("a"),
        album_peak: number("ap"),
        measured: body.get("m").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// The gains kept at one place, read once and written whole through a file beside it.
pub struct Store {
    path: PathBuf,
    entries: Mutex<Option<HashMap<String, FileGain>>>,
}

impl Store {
    pub fn new(path: PathBuf) -> Store {
        Store { path, entries: Mutex::new(None) }
    }

    fn with<T>(&self, work: impl FnOnce(&mut HashMap<String, FileGain>) -> T) -> T {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let loaded = entries.get_or_insert_with(|| {
            let body: Value = std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
            body.as_object().map_or_else(HashMap::new, |all| all.iter().filter_map(|(k, v)| Some((k.clone(), from_json(v)?))).collect())
        });
        work(loaded)
    }

    pub fn get(&self, fingerprint: &str) -> Option<FileGain> {
        self.with(|all| all.get(fingerprint).copied())
    }

    /// Remembers one file and writes the lot; entries are never taken out.
    pub fn put(&self, fingerprint: &str, gain: FileGain) {
        self.with(|all| {
            all.insert(fingerprint.to_owned(), gain);
            let body: Map<String, Value> = all.iter().map(|(k, v)| (k.clone(), to_json(v))).collect();
            if let Err(error) = crate::places::write_whole(&self.path, &Value::Object(body).to_string()) {
                eprintln!("the loudness of the songs could not be kept: {error}");
            }
        });
    }
}

//! The one queue of downloads: every job there is, in order, and whose turn it is (the phone's
//! DownloadQueue.kt, rule for rule, its "WHO GOES FIRST" in its comment). Nothing here touches
//! the disk or the network; the time is handed in, so that the rules are held to in tests. The
//! jobs are JSON objects as the phone's are, written to the same file under the same names
//! (`youtube-downloads.json`), so a job reads the same on both and the Downloaded list is made
//! from them as the phone makes it.
//!
//! Every rule is here, the jobs asked for by name and looked for (`enqueue_find`, `claim_find`,
//! `resolve_find`, rules 4–6), Discover's own (`automatic`, held ones, rules 3, 9 and 10) and a
//! song listened to and not kept (`listen`, rule 9's tap). The background's way in (`takeById`,
//! rule 8) is the phone's alone: a desktop has no task that runs with no window, and the app's
//! own worker fetches Discover's songs.

use serde_json::{Value, json};

use super::failure::{Again, Failure, Trouble};

/// What the worker is to do now.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Fetch this one. It has been marked as being prepared.
    Take(Value),
    /// Nothing may start yet, and something will: ask again in this many milliseconds.
    Wait(i64),
    /// Nothing to do, and nothing that waiting here would bring.
    Idle,
}

/// What has to be told to stop, when a job is cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Nothing,
    Download,
    Search,
}

/// What the queue cannot see for itself and is told each time it is asked (Outside).
#[derive(Default)]
pub struct Outside<'a> {
    pub hand_busy: bool,
    pub finder_waiting: bool,
    pub searching: Option<&'a dyn Fn(&str) -> bool>,
    /// Whether the connection is one Discover's own may use when told to keep to Wi-Fi; none
    /// given is yes, as it is on a computer (see `store::outside`).
    pub wifi: Option<&'a dyn Fn() -> bool>,
}

pub const ACTIVE: &[&str] = &["queued", "finding", "preparing", "downloading", "converting", "saving", "cancelling"];
const CAME_TO_NOTHING: &[&str] = &["failed", "cancelled"];
const FORGOTTEN_AFTER_MS: i64 = 30 * 24 * 60 * 60_000;
pub const FETCHING: &[&str] = &["preparing", "downloading", "converting", "saving", "cancelling"];
pub const FINISHED: &[&str] = &["done", "failed", "cancelled", "missing"];

pub const LIMIT: usize = 500;
pub const FIND_WINDOW_MS: i64 = 2_000;
pub const COOL_DOWN_MS: i64 = 45_000;
pub const FIND_GAP_MS: i64 = 5_000;
pub const FIND_BURST: usize = 5;
pub const FIND_BURST_GAP_MS: i64 = 1_000;
pub const FIND_BURST_WINDOW_MS: i64 = 60_000;
pub const FINDER_PATIENCE_MS: i64 = 10_000;
pub const FIND_LEASE_MS: i64 = 30_000;
pub const RETRY_DELAY_MS: i64 = 20_000;
pub const RETRY_THROTTLED_MS: i64 = 120_000;
pub const POLL_MS: i64 = 250;

// ---- a job's fields, as the phone reads them ----

fn text(job: &Value, key: &str) -> Option<String> {
    job.get(key).and_then(Value::as_str).map(str::to_string)
}
fn status(job: &Value) -> &str {
    job.get("status").and_then(Value::as_str).unwrap_or("")
}
fn video_of(job: &Value) -> &Value {
    job.get("video").unwrap_or(&Value::Null)
}
fn video_id(job: &Value) -> &str {
    video_of(job).get("id").and_then(Value::as_str).unwrap_or("")
}
fn to_find(job: &Value) -> bool {
    video_of(job).get("find").is_some_and(Value::is_object)
}
fn flag(job: &Value, key: &str) -> bool {
    job.get(key).and_then(Value::as_bool).unwrap_or(false)
}
fn automatic(job: &Value) -> bool {
    flag(job, "automatic")
}
fn hold(job: &Value) -> bool {
    flag(job, "hold")
}
fn long(job: &Value, key: &str) -> i64 {
    job.get(key).and_then(Value::as_f64).map_or(0, |n| n as i64)
}
fn active(job: &Value) -> bool {
    ACTIVE.contains(&status(job))
}
fn id_of(job: &Value) -> String {
    text(job, "id").unwrap_or_default()
}

/// The shape of a key of Discover's, and of a job's id: what the phone requires before it
/// names a folder after one (`[a-fA-F0-9-]{36}`).
pub fn is_key(value: &str) -> bool {
    value.len() == 36 && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The place on a record a video was asked for, as a word, or none (placed): what tells two
/// searches for one name apart.
fn placed(video: &Value) -> Option<String> {
    let place = video.get("placement").filter(|p| p.is_object())?;
    let number = |key: &str| place.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    Some(format!("{}|{:?}|{:?}", text(place, "album").unwrap_or_else(|| "null".into()), number("disc"), number("track")))
}

enum Turn {
    Held,
    Rest,
    Cooling(i64),
    Of(Vec<usize>),
}

pub struct Queue {
    pub jobs: Vec<Value>,
    pub paused: bool,
    pub last_ended: i64,
    finder_seen: i64,
    /// When a search for a held job last ended. Not kept: a new run starts with one search
    /// early, which costs nothing.
    last_sought: i64,
    sought_lately: std::collections::VecDeque<i64>,
    /// Something changed in a way worth writing down; cleared by whoever writes.
    pub changed: bool,
    pub state_changed: bool,
    clock: Box<dyn Fn() -> i64 + Send>,
    new_id: Box<dyn FnMut() -> String + Send>,
}

impl Queue {
    pub fn new(clock: impl Fn() -> i64 + Send + 'static, new_id: impl FnMut() -> String + Send + 'static) -> Queue {
        Queue {
            jobs: Vec::new(),
            paused: false,
            last_ended: 0,
            finder_seen: 0,
            last_sought: 0,
            sought_lately: Default::default(),
            changed: false,
            state_changed: false,
            clock: Box::new(clock),
            new_id: Box::new(new_id),
        }
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn since(&self, then: i64) -> i64 {
        let gap = self.now() - then;
        if gap < 0 { i64::MAX } else { gap }
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.jobs.iter().position(|job| text(job, "id").as_deref() == Some(id))
    }

    /// The jobs as they are written down: a list, in the order they are worked through.
    pub fn written(&self) -> String {
        Value::Array(self.jobs.clone()).to_string()
    }

    pub fn read(&mut self, written: &str) {
        if let Ok(Value::Array(jobs)) = serde_json::from_str::<Value>(written) {
            self.jobs.extend(jobs.into_iter().filter(Value::is_object));
        }
    }

    pub fn state_written(&self) -> String {
        json!({"paused": self.paused, "lastEnded": self.last_ended}).to_string()
    }

    pub fn read_state(&mut self, written: &str) {
        if let Ok(kept) = serde_json::from_str::<Value>(written) {
            self.paused = flag(&kept, "paused");
            self.last_ended = long(&kept, "lastEnded");
        }
    }

    /// A search for a held job has ended, however it ended (sought).
    fn sought(&mut self) {
        self.last_sought = self.now();
        self.sought_lately.push_back(self.last_sought);
        while self.sought_lately.len() > FIND_BURST {
            self.sought_lately.pop_front();
        }
    }

    fn find_gap(&self) -> i64 {
        let now = self.now();
        let lately = self.sought_lately.iter().filter(|at| **at <= now && now - **at < FIND_BURST_WINDOW_MS).count();
        if lately < FIND_BURST { FIND_BURST_GAP_MS } else { FIND_GAP_MS }
    }

    fn ended(&mut self) {
        self.last_ended = self.now();
        self.state_changed = true;
    }

    /// A search made by hand has ended: it counts towards rule 3 and is not worth a write.
    pub fn touch(&mut self) {
        self.last_ended = self.now();
    }

    fn fail(job: &mut Value, failed: Option<&Trouble>) {
        job["error"] = failed.map_or(Value::Null, |f| Value::String(f.english()));
        job["errorCode"] = failed.map_or(Value::Null, |f| Value::String(f.failure.code().into()));
    }

    fn end(&mut self, at: usize, to: &str, failed: Option<&Trouble>, worked: bool) {
        let now = self.now();
        let job = &mut self.jobs[at];
        job["status"] = json!(to);
        job["finishedAt"] = json!(now);
        if let Some(map) = job.as_object_mut() {
            map.remove("retryAt");
        }
        Self::fail(job, failed);
        if worked {
            self.ended();
        }
        self.changed = true;
    }

    /// [at] failed while it was fetched or looked for: its one second try, or its end (rule 7).
    fn again(&mut self, at: usize, failed: &Trouble, worked: bool, wait: bool) {
        let how = failed.again();
        let worked = worked && !hold(&self.jobs[at]);
        if how == Again::Never || flag(&self.jobs[at], "retried") {
            return self.end(at, "failed", Some(failed), worked);
        }
        let delay = if !wait {
            0
        } else if how == Again::Later {
            RETRY_THROTTLED_MS
        } else {
            RETRY_DELAY_MS
        };
        let now = self.now();
        let mut job = self.jobs.remove(at);
        job["retried"] = json!(true);
        job["retryAt"] = json!(now + delay);
        job["retryError"] = json!(failed.english());
        job["retryErrorCode"] = json!(failed.failure.code());
        job["status"] = json!("queued");
        job["progress"] = json!(0);
        job["trackId"] = Value::Null;
        if let Some(map) = job.as_object_mut() {
            map.remove("touched");
        }
        Self::fail(&mut job, None);
        let fronted = flag(&job, "fronted");
        let id = id_of(&job);
        self.place(job);
        if fronted && let Some(at) = self.find(&id) {
            self.ahead(at);
        }
        if worked {
            self.ended();
        }
        self.changed = true;
    }

    fn held(&self, job: &Value) -> i64 {
        (long(job, "retryAt") - self.now()).clamp(0, RETRY_THROTTLED_MS)
    }

    fn due(&self, line: Vec<usize>) -> Turn {
        let ready: Vec<usize> = line.iter().copied().filter(|at| self.held(&self.jobs[*at]) == 0).collect();
        if !ready.is_empty() {
            Turn::Of(ready)
        } else {
            Turn::Cooling(line.iter().map(|at| self.held(&self.jobs[*at])).min().unwrap_or(0))
        }
    }

    /// What a process that died left half done (recover): a download under way has its second
    /// try, one being saved is done if its file got there, one being looked for waits again.
    pub fn recover(&mut self, published: &dyn Fn(&Value) -> bool) {
        let mut interrupted = Vec::new();
        for at in 0..self.jobs.len() {
            match status(&self.jobs[at]).to_string().as_str() {
                "saving" => {
                    if published(&self.jobs[at]) {
                        self.jobs[at]["progress"] = json!(100);
                        self.end(at, "done", None, false);
                    } else {
                        interrupted.push(id_of(&self.jobs[at]));
                    }
                }
                "preparing" | "downloading" | "converting" => interrupted.push(id_of(&self.jobs[at])),
                "cancelling" => self.end(at, "cancelled", None, false),
                "finding" => {
                    self.jobs[at]["status"] = json!("queued");
                    self.changed = true;
                }
                _ => {}
            }
        }
        for id in interrupted {
            if let Some(at) = self.find(&id) {
                self.again(at, &Failure::Interrupted.into(), false, false);
            }
        }
        let waiting: Vec<String> =
            self.jobs.iter().filter(|job| status(job) == "queued" && automatic(job)).map(id_of).collect();
        for id in waiting {
            if let Some(at) = self.find(&id) {
                self.rejoin(at);
            }
        }
    }

    /// Where a new or returning job goes: the end of its kind (place).
    fn place(&mut self, job: Value) {
        let at = if automatic(&job) { None } else { self.jobs.iter().position(|j| status(j) == "queued" && automatic(j)) };
        match at {
            Some(at) => self.jobs.insert(at, job),
            None => self.jobs.push(job),
        }
    }

    fn rejoin(&mut self, at: usize) {
        if !automatic(&self.jobs[at]) {
            return;
        }
        let last = self.jobs.iter().rposition(|j| status(j) == "queued" && !automatic(j));
        if let Some(last) = last
            && last > at
        {
            let job = self.jobs.remove(at);
            self.jobs.insert(last, job);
        }
    }

    fn add(&mut self, video: Value, format: &str, folder: &str, discover_key: Option<&str>) -> Result<String, Trouble> {
        if self.jobs.iter().filter(|j| active(j)).count() >= LIMIT {
            return Err(Failure::QueueFull.into());
        }
        let id = (self.new_id)();
        let auto = discover_key.is_some() && video.get("discoverAutomatic").and_then(Value::as_bool).unwrap_or(false);
        let job = json!({
            "id": id, "video": video, "format": format, "discoverKey": discover_key, "folder": folder,
            "status": "queued", "progress": 0, "trackId": null, "error": null, "described": false,
            "createdAt": self.now(), "startedAt": null, "finishedAt": null, "automatic": auto, "cleared": false,
        });
        self.place(job);
        self.changed = true;
        Ok(id)
    }

    fn checked(format: &str, folder: &str, discover_key: Option<&str>) -> Result<String, Trouble> {
        if !["mp3", "original"].contains(&format) {
            return Err(Trouble::with(Failure::Failed, "Unknown format"));
        }
        if let Some(key) = discover_key
            && !is_key(key)
        {
            return Err(Trouble::with(Failure::Failed, "Unknown key"));
        }
        super::data::folder(folder)
    }

    /// A video to fetch; one here already in that format, or on its way, is answered with the
    /// job it has (enqueue).
    pub fn enqueue(&mut self, mut video: Value, format: &str, folder: &str, discover_key: Option<&str>, exists: &dyn Fn(&Value) -> bool) -> Result<String, Trouble> {
        let id = video.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        super::data::url_of(&video)?;
        let destination = Self::checked(format, folder, discover_key)?;
        if let Some(map) = video.as_object_mut() {
            map.remove("find");
        }
        let tape = video.get("tape").is_some();
        let existing = self.jobs.iter().rposition(|j| {
            !to_find(j)
                && video_id(j) == id
                && text(j, "discoverKey").as_deref() == discover_key
                && text(j, "format").as_deref() == Some(format)
                && video_of(j).get("tape").is_some() == tape
                && (active(j) || status(j) == "done")
                && status(j) != "cancelling"
        });
        if let Some(at) = existing {
            if status(&self.jobs[at]) != "done" || exists(&self.jobs[at]) {
                return Ok(id_of(&self.jobs[at]));
            }
            self.jobs[at]["status"] = json!("missing");
            self.jobs[at]["trackId"] = Value::Null;
            self.changed = true;
        }
        self.add(video, format, &destination, discover_key)
    }

    /// All of [videos] or none of them (enqueueBatch).
    pub fn enqueue_batch(&mut self, videos: Vec<Value>, format: &str, folder: &str, exists: &dyn Fn(&Value) -> bool) -> Result<Vec<String>, Trouble> {
        if !(1..=LIMIT).contains(&videos.len()) {
            return Err(Failure::Batch.into());
        }
        let before = self.jobs.clone();
        let mut seen = std::collections::HashSet::new();
        let mut ids = Vec::new();
        for video in videos {
            let id = video.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            if !seen.insert(id) {
                continue;
            }
            match self.enqueue(video, format, folder, None, exists) {
                Ok(id) => ids.push(id),
                Err(error) => {
                    self.jobs = before;
                    return Err(error);
                }
            }
        }
        Ok(ids)
    }

    fn ahead(&mut self, at: usize) {
        let job = self.jobs.remove(at);
        match self.jobs.iter().position(|j| status(j) == "queued") {
            Some(first) => self.jobs.insert(first, job),
            None => self.jobs.push(job),
        }
    }

    /// Rules 1 to 3 (turn).
    fn turn(&mut self, outside: &Outside) -> Turn {
        let stale: Vec<String> = self
            .jobs
            .iter()
            .filter(|job| {
                let searching = outside.searching.is_some_and(|s| s(&id_of(job)));
                status(job) == "finding" && !searching && self.since(long(job, "touched")) >= FIND_LEASE_MS
            })
            .map(id_of)
            .collect();
        for id in stale {
            if let Some(at) = self.find(&id) {
                self.jobs[at]["status"] = json!("queued");
                self.rejoin(at);
                self.changed = true;
            }
        }
        if self.paused {
            return Turn::Rest;
        }
        if outside.hand_busy || self.jobs.iter().any(|j| FETCHING.contains(&status(j)) || status(j) == "finding") {
            return Turn::Held;
        }
        let waiting: Vec<usize> = (0..self.jobs.len()).filter(|at| status(&self.jobs[*at]) == "queued").collect();
        let asked: Vec<usize> = waiting.iter().copied().filter(|at| !automatic(&self.jobs[*at])).collect();
        if !asked.is_empty() {
            return self.due(asked);
        }
        if waiting.is_empty() {
            return Turn::Rest;
        }
        let quiet = self.since(self.last_ended);
        if quiet >= COOL_DOWN_MS {
            return self.due(waiting);
        }
        let ahead: Vec<usize> = waiting.iter().copied().filter(|at| hold(&self.jobs[*at]) && to_find(&self.jobs[*at])).collect();
        if ahead.is_empty() {
            return Turn::Cooling(COOL_DOWN_MS - quiet);
        }
        let gap = self.find_gap();
        if quiet < gap { Turn::Cooling(gap - quiet) } else { self.due(ahead) }
    }

    fn names_to_fetch(&self, line: &[usize]) -> bool {
        line.iter().any(|at| to_find(&self.jobs[*at]) && !hold(&self.jobs[*at]))
    }

    fn begun(&mut self, at: usize) {
        if self.jobs[at].get("startedAt").is_none_or(Value::is_null) {
            self.jobs[at]["startedAt"] = json!(self.now());
        }
    }

    fn finder_there(&self, outside: &Outside) -> bool {
        outside.finder_waiting || self.since(self.finder_seen) < FINDER_PATIENCE_MS
    }

    /// The worker's question: rules 3 to 6 (next).
    pub fn next(&mut self, outside: &Outside) -> Next {
        loop {
            let line = match self.turn(outside) {
                Turn::Held => return Next::Wait(POLL_MS),
                Turn::Rest => return Next::Idle,
                Turn::Cooling(millis) => return Next::Wait(millis),
                Turn::Of(line) => line,
            };
            let Some(ready) = line.iter().copied().find(|at| !to_find(&self.jobs[*at])) else {
                return if self.names_to_fetch(&line) && self.finder_there(outside) { Next::Wait(POLL_MS) } else { Next::Idle };
            };
            let quiet = self.since(self.last_ended);
            if to_find(&self.jobs[line[0]]) && quiet < FIND_WINDOW_MS {
                return Next::Wait(FIND_WINDOW_MS - quiet);
            }
            if self.barred(ready, outside) {
                continue;
            }
            self.begun(ready);
            self.jobs[ready]["status"] = json!("preparing");
            self.changed = true;
            return Next::Take(self.jobs[ready].clone());
        }
    }

    /// Discover's own may be told to keep off a connection that is not Wi-Fi. Said when its
    /// turn comes, as it always was, and not before (barred).
    fn barred(&mut self, at: usize, outside: &Outside) -> bool {
        let wifi_only = video_of(&self.jobs[at]).get("discoverWifiOnly").and_then(Value::as_bool).unwrap_or(false);
        if !wifi_only || outside.wifi.is_none_or(|wifi| wifi()) {
            return false;
        }
        self.end(at, "failed", Some(&Failure::WaitingWifi.into()), false);
        true
    }

    /// Whether a worker would have anything to do, were one started (wants).
    pub fn wants(&mut self, outside: &Outside) -> bool {
        match self.turn(outside) {
            Turn::Held => outside.hand_busy || self.jobs.iter().any(|j| FETCHING.contains(&status(j)) || (status(j) == "finding" && !hold(j))),
            Turn::Rest | Turn::Cooling(_) => false,
            Turn::Of(line) => line.iter().any(|at| !to_find(&self.jobs[*at])) || (self.names_to_fetch(&line) && self.finder_there(outside)),
        }
    }

    fn asked(job: &mut Value) {
        job["automatic"] = json!(false);
        if let Some(video) = job.get_mut("video") {
            for name in ["discoverAutomatic", "discoverWifiOnly"] {
                if video.get(name).is_some() {
                    video[name] = json!(false);
                }
            }
        }
    }

    /// A video to listen to without keeping it (listen): fetched first of everything waiting,
    /// into the app's own files rather than the library, as a song of Discover's is, and kept
    /// only when somebody keeps it. It is given a key of its own, as Discover's are, which is
    /// what tells all that reads the queue that its file is not the library's; and the video
    /// says `listen`, which tells it from Discover's. One already fetched, or on its way, is
    /// answered with the job it has, put first if it is waiting.
    pub fn listen(&mut self, mut video: Value, format: &str, folder: &str, exists: &dyn Fn(&Value) -> bool) -> Result<String, Trouble> {
        let id = video.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        super::data::url(&id)?;
        if let Some(map) = video.as_object_mut() {
            map.remove("find");
            map.insert("listen".into(), json!(true));
        }
        // Only a listening job of its own, with its key: a song listened to and kept leaves a
        // receipt behind that has the video as it was, `listen` and all, with no key and its file
        // in the library, and answered with that one nothing played.
        let existing = self.jobs.iter().rposition(|j| {
            !to_find(j)
                && video_id(j) == id
                && flag(video_of(j), "listen")
                && text(j, "discoverKey").is_some()
                && (active(j) || status(j) == "done")
                && status(j) != "cancelling"
        });
        if let Some(at) = existing
            && (status(&self.jobs[at]) != "done" || exists(&self.jobs[at]))
        {
            let found = id_of(&self.jobs[at]);
            if status(&self.jobs[at]) != "done" {
                self.first(at);
            }
            return Ok(found);
        }
        let key = (self.new_id)();
        let destination = Self::checked(format, folder, Some(&key))?;
        let added = self.add(video, format, &destination, Some(&key))?;
        if let Some(at) = self.find(&added) {
            self.first(at);
        }
        Ok(added)
    }

    /// A song to fetch by name (enqueueFind): a job like any other, in its place in the list,
    /// with what to look for in `video.find` and no video yet.
    ///
    /// Asked for twice, it is one job. Discover's is known by its key, which is the recording;
    /// anybody else's by what it looks for and the place on a record it is for. [front] is a
    /// tap (rule 9); [hold_it] is Discover looking for it ahead of anybody wanting it (rule 10).
    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_find(&mut self, mut video: Value, format: &str, folder: &str, discover_key: Option<&str>, exists: &dyn Fn(&Value) -> bool, front: bool, hold_it: bool) -> Result<String, Trouble> {
        let destination = Self::checked(format, folder, discover_key)?;
        let query = video.get("find").and_then(|find| find.get("query")).and_then(Value::as_str).unwrap_or("").trim().to_string();
        if !(1..=500).contains(&query.encode_utf16().count()) {
            return Err(Failure::Query.into());
        }
        video["id"] = json!("");
        video["url"] = json!("");
        let waiting = |job: &Value| active(job) && status(job) != "cancelling";
        let existing = match discover_key {
            Some(key) => self.jobs.iter().rposition(|j| text(j, "discoverKey").as_deref() == Some(key) && (waiting(j) || status(j) == "done" || status(j) == "found")),
            None => self.jobs.iter().rposition(|j| {
                text(j, "discoverKey").is_none()
                    && waiting(j)
                    && to_find(j)
                    && video_of(j)["find"].get("query").and_then(Value::as_str).unwrap_or("").trim() == query
                    && placed(video_of(j)) == placed(&video)
            }),
        };
        if let Some(at) = existing {
            if status(&self.jobs[at]) != "done" || exists(&self.jobs[at]) {
                let found = id_of(&self.jobs[at]);
                // Wanted now, by whoever is asking without `hold`: a held job is let go. Asked to
                // be held again, it already is.
                if !hold_it && hold(&self.jobs[at]) {
                    self.release(at, Some(&video));
                }
                if front && let Some(at) = self.find(&found) {
                    self.first(at);
                }
                return Ok(found);
            }
            self.jobs[at]["status"] = json!("missing");
            self.jobs[at]["trackId"] = Value::Null;
            self.changed = true;
        }
        // Tapped again after its download failed: the video was found the first time and is
        // still the one, so the job that has it is put back rather than a new one made to be
        // searched for all over again.
        if front && let Some(key) = discover_key {
            let stopped = self.jobs.iter().rposition(|j| {
                text(j, "discoverKey").as_deref() == Some(key) && ["failed", "cancelled"].contains(&status(j)) && !to_find(j)
            });
            if let Some(at) = stopped {
                let stopped = id_of(&self.jobs[at]);
                if self.retry(&stopped)? {
                    if let Some(at) = self.find(&stopped) {
                        self.first(at);
                    }
                    return Ok(stopped);
                }
            }
        }
        self.finder_seen = self.now();
        let id = self.add(video, format, &destination, discover_key)?;
        if let Some(at) = self.find(&id) {
            // Only Discover holds, and never what somebody is waiting for.
            if hold_it && !front && discover_key.is_some() {
                self.jobs[at]["hold"] = json!(true);
            }
            if front {
                self.first(at);
            }
        }
        Ok(id)
    }

    /// Puts [at] ahead of everything that is waiting: rule 9 (first). It becomes a person's
    /// job on the way, and one that was waiting for its second try has it now: whoever tapped
    /// it is not going to stand there for the two minutes it was put off by. A job already
    /// being looked for or fetched is left where it is, since it is first already.
    fn first(&mut self, at: usize) {
        let job = &mut self.jobs[at];
        Self::asked(job);
        if let Some(map) = job.as_object_mut() {
            map.remove("retryAt");
        }
        // Remembered, for the second try the queue gives it by itself: see `again`.
        job["fronted"] = json!(true);
        if status(job) == "queued" {
            self.ahead(at);
        }
        self.changed = true;
    }

    /// Lets a held job go: from here on it is a download like any other of its kind, rule 10
    /// (release). One whose video is known goes to the end of its kind; one still to be looked
    /// for only stops being held. Whether it is Discover's own, and whether it may use a
    /// connection that is not Wi-Fi, is what [request] says and not what was said when it was
    /// held.
    fn release(&mut self, at: usize, request: Option<&Value>) {
        let job = &mut self.jobs[at];
        if let Some(map) = job.as_object_mut() {
            map.remove("hold");
        }
        if let Some(request) = request {
            for name in ["discoverAutomatic", "discoverWifiOnly"] {
                job["video"][name] = json!(flag(request, name));
            }
            job["automatic"] = json!(flag(request, "discoverAutomatic"));
        }
        if status(job) == "found" {
            job["status"] = json!("queued");
            job["progress"] = json!(0);
            let job = self.jobs.remove(at);
            self.place(job);
        }
        self.changed = true;
    }

    /// Puts back every search under way for a held job, and answers which they were, for
    /// whoever has to stop them (giveWay): somebody has just tapped a song, and a search made on
    /// the chance of a tap must not be the thing a tap waits for.
    pub fn give_way(&mut self) -> Vec<String> {
        let mut under = Vec::new();
        for job in &mut self.jobs {
            if status(job) == "finding" && hold(job) {
                job["status"] = json!("queued");
                if let Some(map) = job.as_object_mut() {
                    map.remove("touched");
                }
                under.push(id_of(job));
            }
        }
        if !under.is_empty() {
            self.changed = true;
            // Not to be taken up again the moment it is put down: its search is still stopping.
            self.last_sought = self.now();
        }
        under
    }

    /// Whether any job is waiting for its video to be looked for: what a finder stays for.
    pub fn names_waiting(&self) -> bool {
        self.jobs.iter().any(|j| status(j) == "queued" && to_find(j))
    }

    /// The finder's question (claimFind): the job whose video may be looked for now, marked as
    /// being looked for, or none where it is not a search's turn. Asking is also how the worker
    /// knows there is somebody to do the looking (rule 6), so it counts whatever the answer.
    pub fn claim_find(&mut self, outside: &Outside) -> Option<Value> {
        self.finder_seen = self.now();
        loop {
            let Turn::Of(line) = self.turn(outside) else { return None };
            let first = line[0];
            if !to_find(&self.jobs[first]) {
                return None;
            }
            // Rule 10: searches made ahead keep a little apart from each other.
            if hold(&self.jobs[first]) && self.since(self.last_sought) < self.find_gap() {
                return None;
            }
            if self.barred(first, outside) {
                continue;
            }
            self.begun(first);
            let now = self.now();
            self.jobs[first]["status"] = json!("finding");
            self.jobs[first]["touched"] = json!(now);
            self.changed = true;
            return Some(self.jobs[first].clone());
        }
    }

    pub fn is_finding(&self, id: &str) -> bool {
        self.find(id).is_some_and(|at| status(&self.jobs[at]) == "finding")
    }

    /// The song being looked for, for the queue's page to name (findingTitle).
    #[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
    pub fn finding_title(&self) -> Option<String> {
        self.jobs.iter().find(|j| status(j) == "finding").and_then(|j| text(video_of(j), "title"))
    }

    /// A search for [id] came back: the choosing is quick, and is given the same grace again.
    pub fn searched(&mut self, id: &str) {
        let now = self.now();
        if let Some(at) = self.find(id).filter(|at| status(&self.jobs[*at]) == "finding") {
            self.jobs[at]["touched"] = json!(now);
        }
        self.finder_seen = now;
    }

    /// The search for [id] was put off for one made by hand: it waits its turn again, where it
    /// was (requeueFind).
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn requeue_find(&mut self, id: &str) {
        let Some(at) = self.find(id).filter(|at| status(&self.jobs[*at]) == "finding") else { return };
        self.jobs[at]["status"] = json!("queued");
        let held = hold(&self.jobs[at]);
        self.rejoin(at);
        self.finder_seen = self.now();
        if held { self.sought() } else { self.ended() }
        self.changed = true;
    }

    /// The search for [id] did not go through (failFind).
    pub fn fail_find(&mut self, id: &str, failed: &Trouble) {
        let Some(at) = self.find(id).filter(|at| status(&self.jobs[*at]) == "finding") else { return };
        self.finder_seen = self.now();
        if hold(&self.jobs[at]) {
            self.sought();
        }
        self.again(at, failed, true, true);
    }

    /// What looking for [id] came to (resolveFind). With a video the job becomes an ordinary
    /// download in the place it already had, keeping what whoever asked for it attached; with
    /// none it has failed, for want of a recording that fits.
    ///
    /// A video the queue already has is not fetched a second time. Discover's job is dropped,
    /// and Discover finds the other by its key; anybody else's hands what it carried to the job
    /// that is there, unless that one is for another record, when both are fetched.
    pub fn resolve_find(&mut self, id: &str, found: Option<&Value>, exists: &dyn Fn(&Value) -> bool) -> Result<(), Trouble> {
        let Some(at) = self.find(id).filter(|at| status(&self.jobs[*at]) == "finding") else { return Ok(()) };
        self.finder_seen = self.now();
        let held = hold(&self.jobs[at]);
        if held {
            self.sought();
        }
        // A search made ahead is not work to wait after: rule 10.
        let Some(found) = found else {
            self.end(at, "failed", Some(&Failure::NoMatch.into()), !held);
            return Ok(());
        };
        let chosen = found.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let url = match super::data::url(&chosen) {
            Ok(url) => url,
            Err(trouble) => {
                self.end(at, "failed", Some(&trouble), true);
                return Err(trouble);
            }
        };
        let key = text(&self.jobs[at], "discoverKey");
        let format = text(&self.jobs[at], "format");
        let mine = placed(video_of(&self.jobs[at]));
        let twin = self.jobs.iter().enumerate().rev().find(|(other, j)| {
            *other != at
                && !to_find(j)
                && video_id(j) == chosen
                && text(j, "discoverKey") == key
                && text(j, "format") == format
                && ((active(j) && status(j) != "cancelling") || status(j) == "done")
        }).map(|(other, _)| other);
        if let Some(twin) = twin {
            let theirs = placed(video_of(&self.jobs[twin]));
            if status(&self.jobs[twin]) == "done" && !exists(&self.jobs[twin]) {
                self.jobs[twin]["status"] = json!("missing");
                self.jobs[twin]["trackId"] = Value::Null;
            } else if key.is_some() {
                self.jobs.remove(at);
                self.ended();
                self.changed = true;
                return Ok(());
            } else if theirs.is_none() || theirs == mine {
                let given = video_of(&self.jobs[at]).clone();
                for name in ["placement", "discoveryTitle", "discoveryArtist"] {
                    if let Some(value) = given.get(name)
                        && self.jobs[twin]["video"].get(name).is_none()
                    {
                        self.jobs[twin]["video"][name] = value.clone();
                    }
                }
                // Filed under the record by whoever reads a finished job not gone through.
                if status(&self.jobs[twin]) == "done" && theirs.is_none() && mine.is_some() {
                    self.jobs[twin]["described"] = json!(false);
                }
                self.jobs[twin]["cleared"] = json!(false);
                self.jobs.remove(at);
                self.ended();
                self.changed = true;
                return Ok(());
            }
        }
        let video = &mut self.jobs[at]["video"];
        if let Some(map) = video.as_object_mut() {
            map.remove("find");
        }
        let title = found.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).map(str::to_string)
            .unwrap_or_else(|| text(video, "title").unwrap_or_default());
        let channel = found.get("channel").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| text(video, "channel").unwrap_or_default());
        let thumbnail = found.get("thumbnail").and_then(Value::as_str).filter(|t| t.starts_with("https://")).map_or(Value::Null, |t| json!(t));
        let duration = found.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.).map_or(Value::Null, |d| json!(d));
        video["id"] = json!(chosen);
        video["url"] = json!(url);
        video["title"] = json!(title);
        video["channel"] = json!(channel);
        video["thumbnail"] = thumbnail;
        video["duration"] = duration;
        // Held, it stays as it is, with its video known, until it is asked for: rule 10.
        self.jobs[at]["status"] = json!(if held { "found" } else { "queued" });
        self.jobs[at]["progress"] = json!(0);
        if let Some(map) = self.jobs[at].as_object_mut() {
            map.remove("touched");
        }
        if !held {
            self.rejoin(at);
        }
        self.changed = true;
        Ok(())
    }

    /// A song of Discover's somebody asked to play (prioritizeDiscovery): it may use the
    /// connection there is, and goes first.
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn prioritize_discovery(&mut self, id: &str) {
        let Some(at) = self.jobs.iter().position(|j| id_of(j) == id && text(j, "discoverKey").is_some()) else { return };
        self.jobs[at]["video"]["discoverWifiOnly"] = json!(false);
        self.jobs[at]["video"]["discoverAutomatic"] = json!(false);
        if hold(&self.jobs[at]) {
            self.release(at, None);
        }
        if let Some(at) = self.find(id) {
            self.first(at);
        }
    }

    /// Moves a waiting job to just before another, or for none to the end of what people asked
    /// for (move).
    pub fn move_before(&mut self, id: &str, before: Option<&str>) -> bool {
        let Some(at) = self.find(id).filter(|at| status(&self.jobs[*at]) == "queued") else { return false };
        if before == Some(id) {
            return false;
        }
        let before_id = match before {
            Some(b) => match self.find(b).filter(|at| status(&self.jobs[*at]) == "queued") {
                Some(at) => Some(id_of(&self.jobs[at])),
                None => return false,
            },
            None => None,
        };
        let job = self.jobs.remove(at);
        let to = match &before_id {
            Some(b) => self.find(b),
            None => self.jobs.iter().position(|j| status(j) == "queued" && automatic(j)),
        };
        match to {
            Some(to) => self.jobs.insert(to, job),
            None => self.jobs.push(job),
        }
        let at = self.find(id).unwrap_or(0);
        if automatic(&self.jobs[at]) {
            if self.jobs[at + 1..].iter().any(|j| status(j) == "queued" && !automatic(j)) {
                Self::asked(&mut self.jobs[at]);
            }
        } else if let Some(auto) = self.jobs.iter().position(|j| status(j) == "queued" && automatic(j))
            && auto < at
        {
            let job = self.jobs.remove(at);
            self.jobs.insert(auto, job);
        }
        self.changed = true;
        true
    }

    /// Puts a job that failed, was cancelled or lost its file back in the queue (retry).
    pub fn retry(&mut self, id: &str) -> Result<bool, Trouble> {
        let Some(at) = self.find(id).filter(|at| ["failed", "cancelled", "missing"].contains(&status(&self.jobs[*at]))) else {
            return Ok(false);
        };
        let job = &self.jobs[at];
        let twin = !to_find(job)
            && self.jobs.iter().enumerate().any(|(other, j)| {
                other != at
                    && active(j)
                    && status(j) != "cancelling"
                    && video_id(j) == video_id(job)
                    && text(j, "format") == text(job, "format")
                    && text(j, "discoverKey") == text(job, "discoverKey")
            });
        if twin {
            return Ok(false);
        }
        if self.jobs.iter().filter(|j| active(j)).count() >= LIMIT {
            return Err(Failure::QueueFull.into());
        }
        let mut job = self.jobs.remove(at);
        Self::asked(&mut job);
        for (name, value) in [("status", json!("queued")), ("progress", json!(0)), ("trackId", Value::Null), ("finishedAt", Value::Null), ("startedAt", Value::Null), ("cleared", json!(false))] {
            job[name] = value;
        }
        if let Some(map) = job.as_object_mut() {
            for name in ["retried", "retryAt", "retryError", "retryErrorCode"] {
                map.remove(name);
            }
        }
        Self::fail(&mut job, None);
        self.place(job);
        self.changed = true;
        Ok(true)
    }

    pub fn set_paused(&mut self, value: bool) {
        if self.paused != value {
            self.paused = value;
            self.state_changed = true;
        }
    }

    /// Forgets what was cleared away a month ago and came to nothing (compact).
    pub fn compact(&mut self) -> usize {
        let before = self.now() - FORGOTTEN_AFTER_MS;
        let had = self.jobs.len();
        self.jobs.retain(|job| {
            let when = Some(long(job, "finishedAt")).filter(|t| *t > 0).unwrap_or_else(|| long(job, "createdAt"));
            !(flag(job, "cleared") && CAME_TO_NOTHING.contains(&status(job)) && when < before)
        });
        let gone = had - self.jobs.len();
        if gone > 0 {
            self.changed = true;
        }
        gone
    }

    /// Clears what has finished from the list: marked, not removed (clearFinished).
    pub fn clear_finished(&mut self) {
        for job in &mut self.jobs {
            if FINISHED.contains(&status(job)) && !flag(job, "cleared") {
                job["cleared"] = json!(true);
                self.changed = true;
            }
        }
    }

    pub fn change(&mut self, id: &str, to: &str, progress: i64, error: Option<&Trouble>, track_id: Option<&str>) {
        let Some(at) = self.find(id) else { return };
        let old = status(&self.jobs[at]).to_string();
        if old == "cancelling" && ["downloading", "converting", "preparing"].contains(&to) {
            return;
        }
        if to == "failed"
            && let Some(error) = error
            && FETCHING.contains(&old.as_str())
            && old != "cancelling"
        {
            return self.again(at, error, true, true);
        }
        let now = self.now();
        let job = &mut self.jobs[at];
        job["status"] = json!(to);
        job["progress"] = json!(progress);
        Self::fail(job, error);
        if let Some(track) = track_id {
            job["trackId"] = json!(track);
        }
        let mut worked = false;
        if old != to && FINISHED.contains(&to) {
            job["finishedAt"] = json!(now);
            if let Some(map) = job.as_object_mut() {
                map.remove("retryAt");
            }
            worked = FETCHING.contains(&old.as_str());
        }
        if worked {
            self.ended();
        }
        if old != to || track_id.is_some() {
            self.changed = true;
        }
    }

    pub fn complete(&mut self, id: &str, track_id: &str) {
        let Some(at) = self.find(id) else { return };
        self.jobs[at]["trackId"] = json!(track_id);
        self.jobs[at]["progress"] = json!(100);
        self.end(at, "done", None, true);
    }

    /// Cancels one job, and answers what has to be stopped for it to be so.
    pub fn cancel(&mut self, id: &str) -> Stop {
        let Some(at) = self.find(id) else { return Stop::Nothing };
        match status(&self.jobs[at]) {
            "queued" | "found" => {
                self.end(at, "cancelled", None, false);
                Stop::Nothing
            }
            "finding" => {
                let worked = !hold(&self.jobs[at]);
                self.end(at, "cancelled", None, worked);
                Stop::Search
            }
            "preparing" | "downloading" | "converting" => {
                self.change(id, "cancelling", 0, None, None);
                Stop::Download
            }
            _ => Stop::Nothing,
        }
    }

    pub fn cancel_all(&mut self) -> Vec<(String, Stop)> {
        let ids: Vec<String> = self.jobs.iter().filter(|j| active(j) && !hold(j)).map(id_of).collect();
        ids.into_iter().map(|id| {
            let stop = self.cancel(&id);
            (id, stop)
        }).collect()
    }

    pub fn is_cancelling(&self, id: &str) -> bool {
        self.find(id).is_some_and(|at| status(&self.jobs[at]) == "cancelling")
    }
}

#[cfg(test)]
mod tests {
    //! The rules as the phone's DownloadQueueTest.kt holds them, for what the desktop's queue does.
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    struct Desk {
        queue: Queue,
        time: Arc<AtomicI64>,
    }

    fn desk() -> Desk {
        let time = Arc::new(AtomicI64::new(1_000_000));
        let clock = time.clone();
        let mut count = 0;
        let queue = Queue::new(move || clock.load(Ordering::SeqCst), move || {
            count += 1;
            // Shaped as the phone's ids are, which a key of a song listened to must be.
            format!("00000000-0000-4000-8000-{count:012}")
        });
        Desk { queue, time }
    }

    fn video(n: u32) -> Value {
        json!({"id": format!("video{n:0>6}"), "url": "", "title": format!("Song {n}"), "channel": "Artist", "thumbnail": null, "duration": 200})
    }

    const NOWHERE: &dyn Fn(&Value) -> bool = &|_| false;
    const HERE: &dyn Fn(&Value) -> bool = &|_| true;

    fn take(queue: &mut Queue) -> String {
        match queue.next(&Outside::default()) {
            Next::Take(job) => id_of(&job),
            other => panic!("nothing taken: {other:?}"),
        }
    }

    #[test]
    fn one_thing_at_a_time_in_the_order_asked() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        let b = d.queue.enqueue(video(2), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        assert_eq!(take(&mut d.queue), a);
        assert_eq!(d.queue.next(&Outside::default()), Next::Wait(POLL_MS));
        d.queue.complete(&a, "desktop:1");
        assert_eq!(take(&mut d.queue), b);
    }

    #[test]
    fn the_same_video_asked_twice_is_one_job_until_its_file_is_gone() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        assert_eq!(d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap(), a);
        // Another format is another file.
        assert_ne!(d.queue.enqueue(video(1), "original", "Music/Jukebox", None, NOWHERE).unwrap(), a);
        take(&mut d.queue);
        d.queue.complete(&a, "desktop:1");
        assert_eq!(d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, HERE).unwrap(), a);
        let again = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        assert_ne!(again, a);
        assert_eq!(d.queue.jobs.iter().find(|j| id_of(j) == a).map(status), Some("missing"));
    }

    #[test]
    fn a_failure_trying_again_may_cure_is_tried_once_more_later() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        let b = d.queue.enqueue(video(2), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        take(&mut d.queue);
        d.queue.change(&a, "failed", 0, Some(&Failure::Network.into()), None);
        // Put back behind the other, and passed over until its time comes.
        assert_eq!(take(&mut d.queue), b);
        d.queue.complete(&b, "desktop:2");
        assert_eq!(d.queue.next(&Outside::default()), Next::Wait(RETRY_DELAY_MS));
        d.time.fetch_add(RETRY_DELAY_MS, Ordering::SeqCst);
        assert_eq!(take(&mut d.queue), a);
        d.queue.change(&a, "failed", 0, Some(&Failure::Network.into()), None);
        let job = d.queue.jobs.iter().find(|j| id_of(j) == a).unwrap();
        assert_eq!(status(job), "failed");
        assert_eq!(text(job, "errorCode").as_deref(), Some("ERR_YOUTUBE_NETWORK"));
    }

    #[test]
    fn what_will_not_be_cured_fails_at_once() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        take(&mut d.queue);
        d.queue.change(&a, "failed", 0, Some(&Failure::Unavailable.into()), None);
        assert_eq!(status(&d.queue.jobs[0]), "failed");
        assert_eq!(d.queue.next(&Outside::default()), Next::Idle);
    }

    #[test]
    fn paused_starts_nothing_new() {
        let mut d = desk();
        d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        d.queue.set_paused(true);
        assert_eq!(d.queue.next(&Outside::default()), Next::Idle);
        d.queue.set_paused(false);
        take(&mut d.queue);
    }

    #[test]
    fn cancelling_says_what_to_stop() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        let b = d.queue.enqueue(video(2), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        take(&mut d.queue);
        assert_eq!(d.queue.cancel(&a), Stop::Download);
        assert!(d.queue.is_cancelling(&a));
        // Its progress no longer moves it on.
        d.queue.change(&a, "downloading", 40, None, None);
        assert!(d.queue.is_cancelling(&a));
        assert_eq!(d.queue.cancel(&b), Stop::Nothing);
        assert_eq!(status(&d.queue.jobs[1]), "cancelled");
    }

    #[test]
    fn a_batch_is_all_or_nothing() {
        let mut d = desk();
        for n in 0..(LIMIT as u32 - 1) {
            d.queue.enqueue(video(n), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        }
        let before = d.queue.jobs.len();
        let refused = d.queue.enqueue_batch(vec![video(9001), video(9002)], "mp3", "Music/Jukebox", NOWHERE);
        assert_eq!(refused.unwrap_err().failure, Failure::QueueFull);
        assert_eq!(d.queue.jobs.len(), before);
    }

    #[test]
    fn retrying_puts_it_back_with_a_try_of_its_own() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        take(&mut d.queue);
        d.queue.change(&a, "failed", 0, Some(&Failure::Unavailable.into()), None);
        assert!(d.queue.retry(&a).unwrap());
        assert_eq!(status(&d.queue.jobs[0]), "queued");
        assert!(d.queue.jobs[0].get("error").is_some_and(Value::is_null));
    }

    #[test]
    fn a_job_moves_before_another() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        let b = d.queue.enqueue(video(2), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        assert!(d.queue.move_before(&b, Some(&a)));
        assert_eq!(take(&mut d.queue), b);
    }

    #[test]
    fn a_process_that_died_leaves_its_download_to_be_tried_again() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        take(&mut d.queue);
        d.queue.change(&a, "downloading", 30, None, None);
        let written = d.queue.written();
        let mut again = desk();
        again.queue.read(&written);
        again.queue.recover(&|_| false);
        assert_eq!(status(&again.queue.jobs[0]), "queued");
        assert_eq!(flag(&again.queue.jobs[0], "retried"), true);
        assert_eq!(take(&mut again.queue), a);
    }

    #[test]
    fn what_was_cleared_and_came_to_nothing_is_forgotten_after_a_month() {
        let mut d = desk();
        let a = d.queue.enqueue(video(1), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        let b = d.queue.enqueue(video(2), "mp3", "Music/Jukebox", None, NOWHERE).unwrap();
        d.queue.cancel(&a);
        take(&mut d.queue);
        d.queue.complete(&b, "desktop:2");
        d.queue.clear_finished();
        d.time.fetch_add(FORGOTTEN_AFTER_MS + 1, Ordering::SeqCst);
        assert_eq!(d.queue.compact(), 1);
        assert_eq!(d.queue.jobs.len(), 1);
        assert_eq!(id_of(&d.queue.jobs[0]), b);
    }

    // ---- Jobs asked for by name, songs listened to, a tap, and songs held (rules 4–6, 9, 10),
    // as DownloadQueueTest.kt holds them. ----

    const RECORDING: &str = "11111111-2222-3333-4444-555555555555";
    const ANOTHER: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    const THIRD: &str = "cccccccc-dddd-eeee-ffff-000000000000";

    fn named(title: &str) -> Value {
        json!({"id": "", "url": "", "title": title, "channel": "Linkin Park", "thumbnail": null, "duration": null,
            "find": {"query": format!("Linkin Park {title} official audio"), "artist": "Linkin Park", "title": title, "durationSec": 162}})
    }
    fn place(track: u32, album: &str) -> Value {
        json!({"album": album, "title": format!("Track {track}"), "artist": "Linkin Park", "track": track, "disc": null})
    }
    fn with(mut value: Value, key: &str, given: Value) -> Value {
        value[key] = given;
        value
    }

    impl Desk {
        fn now(&self) -> i64 {
            self.time.load(Ordering::SeqCst)
        }
        fn pass(&self, millis: i64) {
            self.time.fetch_add(millis, Ordering::SeqCst);
        }
        /// The finder is taken to be gone, and nothing to have ended lately.
        fn much_later(&self) {
            self.pass(10 * 60_000);
        }
        fn download(&mut self, n: u32) -> String {
            self.queue.enqueue(video(n), "mp3", "Music", None, HERE).unwrap()
        }
        fn name(&mut self, title: &str) -> String {
            self.queue.enqueue_find(named(title), "mp3", "Music", None, HERE, false, false).unwrap()
        }
        fn own(&mut self, n: u32, key: &str, wifi_only: bool) -> String {
            let video = with(with(video(n), "discoverAutomatic", json!(true)), "discoverWifiOnly", json!(wifi_only));
            self.queue.enqueue(video, "mp3", "Music", Some(key), HERE).unwrap()
        }
        fn own_named(&mut self, title: &str, key: &str) -> String {
            let video = with(with(named(title), "discoverAutomatic", json!(true)), "discoverWifiOnly", json!(false));
            self.queue.enqueue_find(video, "mp3", "Music", Some(key), HERE, false, false).unwrap()
        }
        fn held(&mut self, title: &str, key: &str) -> String {
            let video = with(with(named(title), "discoverAutomatic", json!(true)), "discoverWifiOnly", json!(false));
            self.queue.enqueue_find(video, "original", "Music", Some(key), HERE, false, true).unwrap()
        }
        fn tap(&mut self, title: &str, key: &str) -> String {
            self.queue.enqueue_find(named(title), "original", "Music", Some(key), HERE, true, false).unwrap()
        }
        fn job(&self, id: &str) -> &Value {
            self.queue.jobs.iter().find(|j| id_of(j) == id).unwrap()
        }
        fn status(&self, id: &str) -> String {
            status(self.job(id)).to_string()
        }
        fn order(&self) -> Vec<String> {
            self.queue.jobs.iter().filter(|j| status(j) == "queued").map(id_of).collect()
        }
        fn claimed(&mut self) -> Option<String> {
            self.queue.claim_find(&Outside::default()).map(|j| id_of(&j))
        }
        fn taken(&mut self) -> String {
            take(&mut self.queue)
        }
        fn failing(&mut self, id: &str, failure: Failure) {
            self.queue.change(id, "failed", 0, Some(&failure.into()), None);
        }
    }

    #[test]
    fn a_name_is_looked_for_when_it_is_first_and_becomes_a_download_in_its_place() {
        let mut d = desk();
        let faint_video = with(with(named("Faint"), "placement", place(7, "Meteora")), "discoveryTitle", json!("Faint"));
        let faint = d.queue.enqueue_find(faint_video, "mp3", "Music", None, HERE, false, false).unwrap();
        let numb = d.name("Numb");
        assert_eq!(d.job(&faint)["video"]["id"], json!(""));
        assert_eq!(d.claimed(), Some(faint.clone()));
        assert_eq!(d.status(&faint), "finding");
        // One search at a time, and no download beside it.
        assert_eq!(d.claimed(), None);
        assert!(matches!(d.queue.next(&Outside::default()), Next::Wait(_)));
        let found = with(video(1), "title", json!("Linkin Park - Faint (Official Audio)"));
        d.queue.resolve_find(&faint, Some(&found), HERE).unwrap();
        assert_eq!(d.order(), vec![faint.clone(), numb]);
        let video = &d.job(&faint)["video"];
        assert!(video.get("find").is_none());
        assert_eq!(video["id"], json!("video000001"));
        assert_eq!(video["url"], json!(super::super::data::url("video000001").unwrap()));
        assert_eq!(video["title"], json!("Linkin Park - Faint (Official Audio)"));
        assert_eq!(video["discoveryTitle"], json!("Faint"));
        assert_eq!(video["placement"]["track"], json!(7));
        assert_eq!(d.claimed(), None);
        assert_eq!(d.taken(), faint);
    }

    #[test]
    fn after_each_piece_of_work_a_name_ahead_has_a_moment_to_be_claimed() {
        let mut d = desk();
        let first = d.download(1);
        let faint = d.name("Faint");
        let last = d.download(2);
        assert_eq!(d.taken(), first);
        d.queue.complete(&first, "1");
        assert_eq!(d.queue.next(&Outside::default()), Next::Wait(FIND_WINDOW_MS));
        d.pass(500);
        assert_eq!(d.queue.next(&Outside::default()), Next::Wait(1_500));
        assert_eq!(d.claimed(), Some(faint.clone()));
        d.pass(5_000);
        assert!(matches!(d.queue.next(&Outside::default()), Next::Wait(_)));
        d.queue.resolve_find(&faint, Some(&video(3)), HERE).unwrap();
        assert_eq!(d.taken(), faint);
        d.queue.complete(&faint, "3");
        assert_eq!(d.taken(), last);
    }

    #[test]
    fn with_only_names_the_worker_stays_while_somebody_is_looking() {
        let mut d = desk();
        d.name("Faint");
        assert!(matches!(d.queue.next(&Outside::default()), Next::Wait(_)));
        assert!(d.queue.wants(&Outside::default()));
        d.pass(FINDER_PATIENCE_MS);
        assert_eq!(d.queue.next(&Outside::default()), Next::Idle);
        assert!(!d.queue.wants(&Outside::default()));
        // A claim that is refused is still somebody asking.
        assert_eq!(d.queue.claim_find(&Outside { hand_busy: true, ..Default::default() }), None);
        assert!(d.queue.wants(&Outside::default()));
    }

    #[test]
    fn a_search_that_gave_way_is_made_again_in_its_place() {
        let mut d = desk();
        let faint = d.name("Faint");
        let numb = d.name("Numb");
        d.claimed();
        d.queue.requeue_find(&faint);
        assert_eq!(d.order(), vec![faint.clone(), numb]);
        assert_eq!(d.claimed(), Some(faint));
    }

    #[test]
    fn none_that_fits_is_a_failure_of_its_own_and_retry_looks_again() {
        let mut d = desk();
        let faint = d.name("Faint");
        let numb = d.name("Numb");
        d.claimed();
        d.queue.resolve_find(&faint, None, HERE).unwrap();
        assert_eq!(d.status(&faint), "failed");
        assert_eq!(d.job(&faint)["errorCode"], json!("ERR_DOWNLOAD_NO_MATCH"));
        assert_eq!(d.job(&faint)["finishedAt"], json!(d.now()));
        assert_eq!(d.claimed(), Some(numb.clone()));
        assert!(d.queue.retry(&faint).unwrap());
        assert_eq!(d.order(), vec![faint.clone()]);
        assert!(d.job(&faint)["video"].get("find").is_some());
        d.queue.resolve_find(&numb, None, HERE).unwrap();
        assert_eq!(d.claimed(), Some(faint));
    }

    #[test]
    fn a_search_that_failed_says_why_and_a_video_that_is_not_one_fails_the_job() {
        let mut d = desk();
        let faint = d.name("Faint");
        d.claimed();
        d.queue.fail_find(&faint, &Failure::Outdated.into());
        assert_eq!(d.status(&faint), "failed");
        assert_eq!(d.job(&faint)["errorCode"], json!("ERR_YOUTUBE_OUTDATED"));
        d.queue.resolve_find(&faint, Some(&video(1)), HERE).unwrap();
        assert_eq!(d.status(&faint), "failed");
        let numb = d.name("Numb");
        d.claimed();
        assert!(d.queue.resolve_find(&numb, Some(&json!({"id": "nope"})), HERE).is_err());
        assert_eq!(d.status(&numb), "failed");
    }

    #[test]
    fn asked_for_twice_a_name_is_one_job() {
        let mut d = desk();
        let once = d.queue.enqueue_find(with(named("Faint"), "placement", place(7, "Meteora")), "mp3", "Music", None, HERE, false, false).unwrap();
        let mut seven = place(7, "Meteora");
        seven["track"] = json!(7.0);
        assert_eq!(d.queue.enqueue_find(with(named("Faint"), "placement", seven), "mp3", "Music", None, HERE, false, false).unwrap(), once);
        // The same song for another record is another file.
        assert_ne!(d.queue.enqueue_find(with(named("Faint"), "placement", place(2, "Live in Texas")), "mp3", "Music", None, HERE, false, false).unwrap(), once);
        let discover = d.own_named("Numb", RECORDING);
        assert_eq!(d.own_named("Numb", RECORDING), discover);
        assert_ne!(d.own_named("Numb", ANOTHER), discover);
        let blank = with(named("x"), "find", json!({"query": " "}));
        assert_eq!(d.queue.enqueue_find(blank, "mp3", "Music", None, HERE, false, false).unwrap_err().failure, Failure::Query);
    }

    #[test]
    fn a_video_already_here_is_filed_under_the_record_and_not_fetched_twice() {
        let mut d = desk();
        let had = d.download(1);
        d.taken();
        d.queue.complete(&had, "9");
        let at = d.queue.find(&had).unwrap();
        d.queue.jobs[at]["described"] = json!(true);
        d.queue.jobs[at]["cleared"] = json!(true);
        let asked = with(with(named("Faint"), "placement", place(7, "Meteora")), "discoveryTitle", json!("Faint"));
        let faint = d.queue.enqueue_find(asked, "mp3", "Music", None, HERE, false, false).unwrap();
        d.much_later();
        d.claimed();
        d.queue.resolve_find(&faint, Some(&video(1)), HERE).unwrap();
        assert!(d.queue.find(&faint).is_none());
        assert_eq!(d.job(&had)["video"]["placement"]["track"], json!(7));
        assert_eq!(d.job(&had)["described"], json!(false));
        assert_eq!(d.job(&had)["cleared"], json!(false));
        assert_eq!(d.status(&had), "done");
    }

    #[test]
    fn a_video_whose_file_is_gone_is_fetched_again() {
        let mut d = desk();
        let had = d.download(1);
        d.taken();
        d.queue.complete(&had, "9");
        let faint = d.name("Faint");
        d.much_later();
        d.claimed();
        d.queue.resolve_find(&faint, Some(&video(1)), NOWHERE).unwrap();
        assert_eq!(d.status(&had), "missing");
        assert_eq!(d.status(&faint), "queued");
    }

    #[test]
    fn a_video_listened_to_goes_first_as_one_of_its_own_and_is_one_job_if_asked_again() {
        let mut d = desk();
        let waiting = d.download(1);
        let listened = d.queue.listen(video(2), "original", "Music", HERE).unwrap();
        assert_eq!(d.order(), vec![listened.clone(), waiting]);
        assert_eq!(d.job(&listened)["video"]["listen"], json!(true));
        // A key of its own, as Discover's have: what says its file is not the library's.
        assert!(is_key(d.job(&listened)["discoverKey"].as_str().unwrap()));
        assert_eq!(d.queue.listen(video(2), "original", "Music", HERE).unwrap(), listened);
        // Downloaded for the library, the same video is a job of its own.
        assert_ne!(d.queue.enqueue(video(2), "original", "Music", None, HERE).unwrap(), listened);
    }

    #[test]
    fn a_video_listened_to_and_kept_is_listened_to_again_as_a_new_job_not_its_receipt() {
        let mut d = desk();
        let listened = d.queue.listen(video(2), "original", "Music", HERE).unwrap();
        let at = d.queue.find(&listened).unwrap();
        d.queue.jobs[at]["status"] = json!("done");
        d.queue.jobs[at]["discoverKey"] = Value::Null;
        let again = d.queue.listen(video(2), "original", "Music", HERE).unwrap();
        assert_ne!(again, listened);
        assert!(is_key(d.job(&again)["discoverKey"].as_str().unwrap()));
    }

    #[test]
    fn asked_for_next_one_of_discovers_own_is_no_longer_its_own() {
        let mut d = desk();
        let asked = d.download(1);
        let mine = d.own(2, RECORDING, true);
        d.queue.prioritize_discovery(&mine);
        assert_eq!(d.order(), vec![mine.clone(), asked]);
        assert_eq!(d.job(&mine)["automatic"], json!(false));
        assert_eq!(d.job(&mine)["video"]["discoverWifiOnly"], json!(false));
        let no_wifi: &dyn Fn() -> bool = &|| false;
        match d.queue.next(&Outside { wifi: Some(no_wifi), ..Default::default() }) {
            Next::Take(job) => assert_eq!(id_of(&job), mine),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn wifi_only_is_said_when_its_turn_comes() {
        let mut d = desk();
        let mine = d.own(1, RECORDING, true);
        d.much_later();
        let no_wifi: &dyn Fn() -> bool = &|| false;
        assert_eq!(d.queue.next(&Outside { wifi: Some(no_wifi), ..Default::default() }), Next::Idle);
        assert_eq!(d.status(&mine), "failed");
        assert_eq!(d.job(&mine)["errorCode"], json!("ERR_DOWNLOAD_WAITING_WIFI"));
    }

    #[test]
    fn a_song_somebody_tapped_goes_ahead_of_everything_waiting() {
        let mut d = desk();
        let album = d.name("Faint");
        let video = d.download(1);
        let mine = d.own_named("Numb", RECORDING);
        assert_eq!(d.order(), vec![album.clone(), video.clone(), mine.clone()]);
        let tapped = d.tap("Crawling", ANOTHER);
        assert_eq!(d.order(), vec![tapped.clone(), album, video, mine]);
        assert_eq!(d.job(&tapped)["automatic"], json!(false));
        assert_eq!(d.claimed(), Some(tapped));
    }

    #[test]
    fn tapping_a_song_that_is_already_waiting_moves_it_and_makes_it_somebodys() {
        let mut d = desk();
        let asked = d.download(1);
        let own = with(with(named("Numb"), "discoverAutomatic", json!(true)), "discoverWifiOnly", json!(true));
        let mine = d.queue.enqueue_find(own, "original", "Music", Some(RECORDING), HERE, false, false).unwrap();
        assert_eq!(d.order(), vec![asked.clone(), mine.clone()]);
        assert_eq!(d.tap("Numb", RECORDING), mine);
        assert_eq!(d.order(), vec![mine.clone(), asked]);
        assert_eq!(d.job(&mine)["automatic"], json!(false));
        assert_eq!(d.job(&mine)["video"]["discoverWifiOnly"], json!(false));
        let no_wifi: &dyn Fn() -> bool = &|| false;
        assert_eq!(d.queue.claim_find(&Outside { wifi: Some(no_wifi), ..Default::default() }).map(|j| id_of(&j)), Some(mine));
    }

    #[test]
    fn a_tap_does_not_wait_out_a_second_try() {
        let mut d = desk();
        let mine = d.queue.enqueue_find(named("Numb"), "original", "Music", Some(RECORDING), HERE, false, false).unwrap();
        d.much_later();
        d.claimed();
        d.queue.fail_find(&mine, &Failure::Network.into());
        assert_eq!(d.claimed(), None);
        d.tap("Numb", RECORDING);
        assert_eq!(d.claimed(), Some(mine));
    }

    #[test]
    fn tapped_again_after_its_download_failed_it_is_not_looked_for_again() {
        let mut d = desk();
        let mine = d.tap("Numb", RECORDING);
        assert_eq!(d.claimed(), Some(mine.clone()));
        d.queue.resolve_find(&mine, Some(&video(1)), HERE).unwrap();
        assert_eq!(d.taken(), mine);
        d.failing(&mine, Failure::Unavailable);
        assert_eq!(d.status(&mine), "failed");
        let other = d.download(2);
        assert_eq!(d.tap("Numb", RECORDING), mine);
        assert_eq!(d.order(), vec![mine.clone(), other]);
        assert_eq!(d.claimed(), None);
        assert_eq!(d.taken(), mine);
    }

    #[test]
    fn a_tapped_song_that_fails_once_is_still_first_for_its_second_try() {
        let mut d = desk();
        let tapped = d.tap("Numb", RECORDING);
        let album: Vec<String> = (1..=3).map(|n| d.download(n)).collect();
        assert_eq!(d.claimed(), Some(tapped.clone()));
        d.queue.resolve_find(&tapped, Some(&video(9)), HERE).unwrap();
        assert_eq!(d.taken(), tapped);
        d.failing(&tapped, Failure::Network);
        assert_eq!(d.status(&tapped), "queued");
        let mut order = vec![tapped.clone()];
        order.extend(album.iter().cloned());
        assert_eq!(d.order(), order);
        assert_eq!(d.taken(), album[0]);
        d.queue.complete(&album[0], "1");
        d.pass(RETRY_DELAY_MS);
        assert_eq!(d.taken(), tapped);
        assert_eq!(d.order(), vec![album[1].clone(), album[2].clone()]);
    }

    #[test]
    fn a_held_song_is_found_and_then_stays_as_it_is() {
        let mut d = desk();
        let numb = d.held("Numb", RECORDING);
        d.much_later();
        assert_eq!(d.claimed(), Some(numb.clone()));
        d.queue.resolve_find(&numb, Some(&video(1)), HERE).unwrap();
        assert_eq!(d.status(&numb), "found");
        assert_eq!(d.job(&numb)["video"]["id"], json!("video000001"));
        assert!(d.order().is_empty());
        assert_eq!(d.queue.next(&Outside::default()), Next::Idle);
        assert!(!d.queue.wants(&Outside::default()));
        assert_eq!(d.claimed(), None);
        assert!(!d.queue.names_waiting());
        assert_eq!(d.held("Numb", RECORDING), numb);
        assert_eq!(d.status(&numb), "found");
        let written = d.queue.written();
        let mut again = desk();
        again.queue.read(&written);
        again.queue.recover(&|_| false);
        assert_eq!(status(&again.queue.jobs[0]), "found");
    }

    #[test]
    fn a_tap_lets_a_held_song_go_to_the_front_with_nothing_to_look_for() {
        let mut d = desk();
        let numb = d.held("Numb", RECORDING);
        d.much_later();
        d.claimed();
        d.queue.resolve_find(&numb, Some(&video(1)), HERE).unwrap();
        let album = d.download(2);
        assert_eq!(d.tap("Numb", RECORDING), numb);
        assert_eq!(d.order(), vec![numb.clone(), album]);
        assert_eq!(d.job(&numb)["automatic"], json!(false));
        assert!(d.job(&numb).get("hold").is_none());
        assert_eq!(d.claimed(), None);
        assert_eq!(d.taken(), numb);
    }

    #[test]
    fn the_songs_kept_ready_let_one_go_as_discovers_own_under_the_rule_of_the_day() {
        let mut d = desk();
        let numb = d.held("Numb", RECORDING);
        d.much_later();
        d.claimed();
        d.queue.resolve_find(&numb, Some(&video(1)), HERE).unwrap();
        let asked = d.download(2);
        let own = with(with(named("Numb"), "discoverAutomatic", json!(true)), "discoverWifiOnly", json!(true));
        d.queue.enqueue_find(own, "original", "Music", Some(RECORDING), HERE, false, false).unwrap();
        assert_eq!(d.order(), vec![asked.clone(), numb.clone()]);
        assert_eq!(d.job(&numb)["automatic"], json!(true));
        assert_eq!(d.job(&numb)["video"]["discoverWifiOnly"], json!(true));
        assert_eq!(d.taken(), asked);
        d.queue.complete(&asked, "2");
        assert!(matches!(d.queue.next(&Outside::default()), Next::Wait(_)));
        d.pass(COOL_DOWN_MS);
        assert_eq!(d.taken(), numb);
    }

    #[test]
    fn a_song_let_go_while_it_is_still_being_looked_for_becomes_a_download_when_found() {
        let mut d = desk();
        let numb = d.held("Numb", RECORDING);
        d.much_later();
        assert_eq!(d.claimed(), Some(numb.clone()));
        d.tap("Numb", RECORDING);
        assert_eq!(d.status(&numb), "finding");
        d.queue.resolve_find(&numb, Some(&video(1)), HERE).unwrap();
        assert_eq!(d.status(&numb), "queued");
        assert_eq!(d.taken(), numb);
    }

    #[test]
    fn searches_made_ahead_keep_a_short_gap_and_not_the_long_quiet() {
        let mut d = desk();
        let a = d.held("Numb", RECORDING);
        let b = d.held("Faint", ANOTHER);
        let c = d.held("Crawling", THIRD);
        let asked = d.download(1);
        assert_eq!(d.claimed(), None);
        assert_eq!(d.taken(), asked);
        d.queue.complete(&asked, "1");
        assert_eq!(d.claimed(), None);
        d.pass(FIND_BURST_GAP_MS);
        assert_eq!(d.claimed(), Some(a.clone()));
        d.queue.resolve_find(&a, Some(&video(2)), HERE).unwrap();
        assert_eq!(d.claimed(), None);
        d.pass(FIND_BURST_GAP_MS - 1);
        assert_eq!(d.claimed(), None);
        d.pass(1);
        assert_eq!(d.claimed(), Some(b.clone()));
        let ended = d.queue.last_ended;
        d.queue.resolve_find(&b, None, HERE).unwrap();
        assert_eq!(d.status(&b), "failed");
        assert_eq!(d.queue.last_ended, ended);
        d.pass(FIND_BURST_GAP_MS);
        assert_eq!(d.claimed(), Some(c));
    }

    #[test]
    fn the_first_few_searches_ahead_go_close_together_and_the_rest_keep_the_longer_gap() {
        let mut d = desk();
        let jobs: Vec<String> = (0..9).map(|n| d.held(&format!("Song {n}"), &format!("{n:08}-0000-0000-0000-000000000000"))).collect();
        d.much_later();
        let began = d.now();
        for n in 0..FIND_BURST {
            assert_eq!(d.claimed(), Some(jobs[n].clone()));
            d.pass(2_000);
            d.queue.resolve_find(&jobs[n], Some(&video(n as u32 + 1)), HERE).unwrap();
            assert_eq!(d.claimed(), None);
            d.pass(FIND_BURST_GAP_MS);
        }
        assert_eq!(d.now() - began, FIND_BURST as i64 * 3_000);
        assert_eq!(d.claimed(), None);
        d.pass(FIND_GAP_MS - FIND_BURST_GAP_MS - 1);
        assert_eq!(d.claimed(), None);
        d.pass(1);
        assert_eq!(d.claimed(), Some(jobs[5].clone()));
        d.pass(2_000);
        d.queue.resolve_find(&jobs[5], Some(&video(6)), HERE).unwrap();
        d.pass(FIND_BURST_GAP_MS);
        assert_eq!(d.claimed(), None);
        d.pass(FIND_GAP_MS);
        assert_eq!(d.claimed(), Some(jobs[6].clone()));
        d.queue.resolve_find(&jobs[6], Some(&video(7)), HERE).unwrap();
        d.pass(FIND_BURST_WINDOW_MS);
        assert_eq!(d.claimed(), Some(jobs[7].clone()));
        d.queue.resolve_find(&jobs[7], Some(&video(8)), HERE).unwrap();
        d.pass(FIND_BURST_GAP_MS);
        assert_eq!(d.claimed(), Some(jobs[8].clone()));
    }

    #[test]
    fn nothing_is_brought_up_or_kept_up_for_a_search_made_ahead() {
        let mut d = desk();
        let a = d.held("Numb", RECORDING);
        d.much_later();
        let there = Outside { finder_waiting: true, ..Default::default() };
        assert!(!d.queue.wants(&there));
        assert_eq!(d.queue.next(&there), Next::Idle);
        assert_eq!(d.queue.claim_find(&there).map(|j| id_of(&j)), Some(a.clone()));
        assert!(!d.queue.wants(&there));
        assert!(matches!(d.queue.next(&there), Next::Wait(_)));
        d.queue.resolve_find(&a, Some(&video(1)), HERE).unwrap();
        d.name("Faint");
        assert!(d.queue.wants(&there));
    }

    #[test]
    fn a_tap_does_not_wait_for_a_search_made_ahead() {
        let mut d = desk();
        let a = d.held("Numb", RECORDING);
        d.much_later();
        assert_eq!(d.claimed(), Some(a.clone()));
        let tapped = d.tap("Faint", ANOTHER);
        assert_eq!(d.queue.give_way(), vec![a.clone()]);
        assert_eq!(d.status(&a), "queued");
        assert_eq!(d.job(&a)["hold"], json!(true));
        assert_eq!(d.claimed(), Some(tapped));
        d.queue.fail_find(&a, &Failure::Failed.into());
        assert_eq!(d.status(&a), "queued");
        assert!(!flag(d.job(&a), "retried"));
        assert!(d.queue.give_way().is_empty());
    }

    #[test]
    fn a_held_song_is_cancelled_by_name_and_left_alone_by_cancel_all() {
        let mut d = desk();
        let found = d.held("Numb", RECORDING);
        d.much_later();
        d.claimed();
        d.queue.resolve_find(&found, Some(&video(1)), HERE).unwrap();
        let waiting = d.held("Faint", ANOTHER);
        let asked = d.download(2);
        assert_eq!(d.queue.cancel_all(), vec![(asked, Stop::Nothing)]);
        assert_eq!(d.status(&found), "found");
        assert_eq!(d.status(&waiting), "queued");
        d.queue.clear_finished();
        assert!(!flag(d.job(&found), "cleared"));
        assert_eq!(d.queue.cancel(&found), Stop::Nothing);
        assert_eq!(d.status(&found), "cancelled");
        assert_eq!(d.queue.cancel(&waiting), Stop::Nothing);
        assert_ne!(d.held("Numb", RECORDING), found);
    }

    #[test]
    fn a_search_made_ahead_that_fails_is_tried_once_more_and_then_fails() {
        let mut d = desk();
        let a = d.held("Numb", RECORDING);
        d.much_later();
        d.claimed();
        let ended = d.queue.last_ended;
        d.queue.fail_find(&a, &Failure::Network.into());
        assert_eq!(d.status(&a), "queued");
        assert_eq!(d.queue.last_ended, ended);
        d.pass(RETRY_DELAY_MS);
        assert_eq!(d.claimed(), Some(a.clone()));
        d.queue.fail_find(&a, &Failure::Network.into());
        assert_eq!(d.status(&a), "failed");
    }

    #[test]
    fn a_tap_leaves_what_is_under_way_alone() {
        let mut d = desk();
        let first = d.download(1);
        assert_eq!(d.taken(), first);
        let tapped = d.tap("Numb", RECORDING);
        assert_eq!(d.status(&first), "preparing");
        assert_eq!(d.order(), vec![tapped]);
    }
}

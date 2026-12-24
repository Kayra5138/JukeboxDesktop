//! One connection from a phone (docs/sync-protocol.md §3, §6, §10): the greeting, the key
//! confirmation (and the pairing, when the greeting names a pair shown), then catching up both
//! ways, and after it new entries as they are made, until the connection drops; dropping is
//! normal, and every exchange begins again from the vectors next time.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::apply::{self, Changed, Here};
use super::crypto::{self, Key, Way};
use super::device::Peer;
use super::log::{self, Entry, Vector};
use super::server::{Event, Fetching, Inner, State};
use super::transfer::{self, Landing, Offered};
use super::wire;
use super::live::{self, Handed, Now};
use super::{auto, files, listens, seed};

/// The most entries in one `ops` frame (§6).
pub const BATCH: usize = 500;
/// A batch is closed before its JSON passes this, well inside a frame's 1 MiB.
const BATCH_BYTES: usize = 768 * 1024;
/// New entries made while connected are sent at most this often (§6).
const DEBOUNCE: Duration = Duration::from_secs(2);
/// How long the greeting and the key confirmation may take.
const GREETING: Duration = Duration::from_secs(20);
/// How often the connection looks for entries made here and for Sync now.
const TICK: Duration = Duration::from_millis(250);
/// How often the window is told how a fetch goes while a song comes.
const TELL_EVERY: Duration = Duration::from_millis(200);

fn now_ms() -> i64 {
    crate::library::now_ms()
}

/// What the greeting decided: whose key, and whether this connection pairs.
struct Greeted {
    id: String,
    name: String,
    kind: String,
    key: Key,
    pairing: bool,
    client: Vec<u8>,
    server: [u8; 32],
}

/// A greeting read: its client and key, or nothing, and the connection closed without a word
/// (§3.2).
fn greet(inner: &Inner, stream: &mut TcpStream) -> Option<Greeted> {
    let hi = wire::read_plain(stream).ok()?;
    if hi["t"] != "hi" || hi["v"] != 1 {
        return None;
    }
    let id = hi["id"].as_str().filter(|id| !id.is_empty())?.to_string();
    let client = crypto::from_b64(hi["n"].as_str()?).filter(|n| n.len() == 32)?;
    let state = inner.state.lock().unwrap();
    let (key, pairing) = match hi["pair"].as_str() {
        Some(tag) => (state.pending.as_ref()?.meant(tag)?.key, true),
        None => (crypto::from_hex(&state.kept.peer(&id)?.key)?.try_into().ok()?, false),
    };
    let me = state.kept.id.clone();
    drop(state);
    let server: [u8; 32] = crypto::random_bytes();
    let answer = json!({"t": "hi", "v": 1, "id": me, "name": inner.config.name, "kind": "desktop", "n": crypto::b64(&server)});
    wire::write_plain(stream, &answer).ok()?;
    Some(Greeted {
        id,
        name: hi["name"].as_str().unwrap_or("").to_string(),
        kind: hi["kind"].as_str().unwrap_or("phone").to_string(),
        key,
        pairing,
        client,
        server,
    })
}

/// A failed key confirmation on a pairing connection counts against the pair shown; at its
/// third, the pair is dropped and a new one shown (§3.1).
fn failed_pairing(inner: &Inner) {
    let mut state = inner.state.lock().unwrap();
    if let Some(pending) = state.pending.as_mut()
        && pending.failed()
    {
        state.pending = Some(super::pairing::Pending::new());
        drop(state);
        inner.tell(Event::Status);
    }
}

/// Serves one connection to its end.
pub fn serve(inner: Arc<Inner>, mut stream: TcpStream) {
    if inner.stopped.load(Ordering::SeqCst) {
        return;
    }
    let _ = stream.set_read_timeout(Some(GREETING));
    let _ = stream.set_nodelay(true);
    let Some(greeted) = greet(&inner, &mut stream) else { return };
    let (cs, sc) = crypto::session_keys(&greeted.key, &greeted.client, &greeted.server);
    let (mut reading, mut writing) = (Way::new(&cs), Way::new(&sc));
    let ready = json!({"t": "ready", "n": [crypto::b64(&greeted.client), crypto::b64(&greeted.server)]});
    if wire::write_sealed(&mut stream, &mut writing, &ready).is_err() {
        return;
    }
    match wire::read_sealed(&mut stream, &mut reading) {
        Ok(Some(said)) if said == ready => {}
        _ => {
            if greeted.pairing {
                failed_pairing(&inner);
            }
            return;
        }
    }
    let address = stream.peer_addr().ok().map(|a| a.to_string());
    {
        let mut state = inner.state.lock().unwrap();
        if greeted.pairing {
            state.kept.peers.retain(|peer| peer.id != greeted.id);
            state.kept.peers.push(Peer {
                id: greeted.id.clone(),
                name: greeted.name.clone(),
                kind: greeted.kind.clone(),
                key: crypto::hex(&greeted.key),
                paired_at: now_ms(),
                ..Peer::default()
            });
            state.pending = None;
        }
        let Some(peer) = state.kept.peer_mut(&greeted.id) else { return };
        peer.address = address;
        if !greeted.name.is_empty() {
            peer.name = greeted.name.clone();
        }
        let kept = state.kept.clone();
        if let Ok(open) = stream.try_clone() {
            if let Some(old) = state.open.insert(greeted.id.clone(), open) {
                let _ = old.shutdown(std::net::Shutdown::Both);
            }
        }
        drop(state);
        inner.save(&kept);
    }
    inner.tell(Event::Status);
    let _ = stream.set_read_timeout(None);
    // Which connection this is (the phone's end of it), to let go of only its own place in `open`.
    let stream_id = stream.peer_addr().ok();
    let outcome = catch_up(&inner, &greeted.id, stream, reading, writing);
    if let Err(error) = outcome {
        eprintln!("sync with {}: {error}", greeted.name);
    }
    // Only this session's own entry let go: the phone may already have opened a newer one, which
    // took the place of this in `open` (and shut it), and that one is still connected. Removing by
    // the phone's id alone showed it as gone while it was there.
    let mine = stream_id.as_ref();
    let mut state = inner.state.lock().unwrap();
    let ours = state.open.get(&greeted.id).and_then(|open| open.peer_addr().ok());
    if mine.is_none() || ours.as_ref() == mine {
        state.open.remove(&greeted.id);
    }
    drop(state);
    inner.tell(Event::Status);
}

/// What the other side said, from the reading thread; or what the window asks of this
/// connection (`Server::ask_songs`, `fetch`, `stop_fetching`), through the same channel so that
/// one wait hears both.
pub(super) enum Heard {
    Said(Value),
    Unreadable,
    Closed,
    Asked(Ask),
}

/// What is asked of a connection from here (§8).
pub(super) enum Ask {
    /// The phone's songs, every page, less what is here.
    Songs,
    /// The songs kept to fetch from this phone (`State::fetches`), one at a time.
    Fetch,
    /// Fetching stopped.
    Stop,
    /// The switch for fetching by itself turned: what is new looked for (§8.2b).
    Auto,
    /// What this device plays changed (`Server::playing_is`): `now` sent.
    Now,
    /// "Continue here": the other device asked to give its playing (§7.3).
    HandGive,
    /// "Continue there": these songs of this device's played on the other from [index], at [pos].
    PlayThere { tracks: Vec<String>, index: usize, pos: i64 },
    /// Paused for the other device's `hand.give`: the final `now`, then `given`.
    Given,
    /// What the other device asked cannot be done here.
    Refuse(String),
    /// This device's output latency told anew (`Server::latency_is`): `latency` sent.
    Latency,
    /// A frame for the other device as it is (`Server::do_there`, `ready`, `no fetching`).
    Do(Value),
    /// Asked of the other device while linked (§7.4), its songs named by sid first.
    Want(super::linked::Want),
}

/// [songs] added to those kept to fetch from [peer], each once.
pub(super) fn queue_fetches(state: &mut State, peer: &str, songs: Vec<Offered>) {
    queue_fetches_at(state, peer, songs, false);
}

/// As `queue_fetches`, ahead of the rest where [first] (a song waited for to be played, §7.3).
pub(super) fn queue_fetches_at(state: &mut State, peer: &str, songs: Vec<Offered>, first: bool) {
    let left = state.fetches.entry(peer.to_string()).or_default();
    for song in songs {
        let had = left.iter().position(|kept| kept.sid == song.sid);
        match (had, first) {
            (Some(at), true) => {
                let song = left.remove(at);
                left.insert(0, song);
            }
            (None, true) => left.insert(0, song),
            (None, false) => left.push(song),
            (Some(_), false) => {}
        }
    }
    if left.is_empty() {
        state.fetches.remove(peer);
    }
}

fn read_on(mut stream: TcpStream, mut way: Way, heard: mpsc::Sender<Heard>) {
    loop {
        let said = match wire::read_sealed(&mut stream, &mut way) {
            Ok(Some(said)) => Heard::Said(said),
            Ok(None) => Heard::Unreadable,
            Err(_) => Heard::Closed,
        };
        let closed = matches!(said, Heard::Closed);
        if heard.send(said).is_err() || closed {
            return;
        }
    }
}

/// The connection's writing half, shared with the threads that answer with files and pages, so
/// that their frames and the connection's own go out one whole frame at a time, each under the
/// next nonce.
#[derive(Clone)]
struct Writer(Arc<Mutex<(TcpStream, Way)>>);

impl Writer {
    fn send(&self, said: &Value) -> std::io::Result<()> {
        let mut writing = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (stream, way) = &mut *writing;
        wire::write_sealed(stream, way, said)
    }
}

/// A song coming from the other device (§8.2): what it is, where it goes, its part.
struct Coming {
    offered: Offered,
    part: PathBuf,
    /// Asked for again from nothing once, after it came wrong.
    again: bool,
}

/// One connection's catching up (§6) and what follows it.
struct Exchange<'a> {
    inner: &'a Inner,
    peer: String,
    db: Connection,
    here: Here,
    writer: Writer,
    /// What the other side holds, as far as is known: its `have`, its acks and what was sent.
    theirs: Vector,
    /// Whether the other side's `have` has come, so that what it lacks can be sent.
    heard_have: bool,
    sent_even: bool,
    heard_even: bool,
    /// A round of catching up is under way: this side's `have` sent, not both evens yet. A `have`
    /// heard outside one begins a new round (§6, the open link).
    round: bool,
    /// When entries made here were first seen unsent.
    unsent_since: Option<Instant>,
    /// When the history was last looked at for listening not yet logged.
    listened_at: Instant,
    /// The pictures asked for on this connection, by hash.
    asked: Vec<String>,
    /// The file being sent, stopped by raising it: one at a time per link (§8.2).
    sending: Option<Arc<AtomicBool>>,
    /// The other device's songs, as its pages come; whether the window asked for them, and
    /// whether what is new among them is fetched by itself (§8.2b).
    listing: Option<Vec<Offered>>,
    listing_shown: bool,
    /// The songs waited for that the phone named no file for (auto::starving), being looked for
    /// in its list; asked once a connection.
    listing_for: Option<Vec<String>>,
    starving_asked: bool,
    /// Something new may have come on the other device: its songs are listed again once
    /// nothing else is under way.
    auto_wanted: bool,
    /// Songs being fetched, and the one coming.
    fetching: Option<Fetching>,
    coming: Option<Coming>,
    told_at: Instant,
    /// The telling of what plays here last sent as `now`, and when (§7.2).
    now_sent: Option<u64>,
    now_sent_at: Instant,
    /// The output latency last said on this connection (§7.1), and whether the other device's
    /// own `now` has come yet: its live part is up only then, and drops what came before it.
    latency_sent: Option<i64>,
    heard_their_now: bool,
}

impl Exchange<'_> {
    fn send(&mut self, said: &Value) -> std::io::Result<()> {
        self.writer.send(said)
    }

    fn have(&mut self) -> std::io::Result<()> {
        let held = log::vector(&self.db).map_err(std::io::Error::other)?;
        self.round = true;
        self.catching(true);
        self.send(&json!({"t": "have", "v": held}))
    }

    /// Whether a round is under way with this peer, kept where the page reads it (Sync now
    /// running), told where it changes.
    fn catching(&self, now: bool) {
        let mut state = self.inner.state.lock().unwrap();
        let changed = if now { state.catching.insert(self.peer.clone()) } else { state.catching.remove(&self.peer) };
        drop(state);
        if changed {
            self.inner.tell(Event::Status);
        }
    }

    /// The other device's songs asked for, every page, for the window; joined to a listing
    /// under way. Only the page of songs only on the phone asks: what is new comes by itself
    /// from what the phone's abouts say (`want_auto`).
    fn list_songs(&mut self) -> std::io::Result<()> {
        self.listing_shown = true;
        if self.listing.is_some() {
            return Ok(());
        }
        self.listing = Some(Vec::new());
        self.send(&json!({"t": "songs?", "from": 0}))
    }

    /// What is new on the other device looked for, where fetching by itself is on (§8.2b): now,
    /// or once the fetch or round under way is done.
    fn want_auto(&mut self) -> std::io::Result<()> {
        if !auto::is_on(&self.db) {
            self.auto_wanted = false;
            return Ok(());
        }
        if self.fetching.is_some() || self.round {
            self.auto_wanted = true;
            return Ok(());
        }
        self.auto_wanted = false;
        let failures = self.inner.state.lock().unwrap().failures.get(&self.peer).cloned().unwrap_or_default();
        // Songs waited for that the phone named no file for: looked for in its list, once.
        if !self.starving_asked {
            let starving = auto::starving(&self.db, &self.peer).map_err(std::io::Error::other)?;
            if !starving.is_empty() {
                self.starving_asked = true;
                self.listing_for = Some(starving);
                if self.listing.is_none() {
                    self.listing = Some(Vec::new());
                    self.send(&json!({"t": "songs?", "from": 0}))?;
                }
            }
        }
        let candidates = auto::from_log(&self.db, &self.peer, &failures).map_err(std::io::Error::other)?;
        if candidates.is_empty() {
            return Ok(());
        }
        let lacking = transfer::lacking(&self.db, &self.here.home, self.here.me.as_ref(), candidates).map_err(std::io::Error::other)?;
        if !lacking.is_empty() {
            queue_fetches(&mut self.inner.state.lock().unwrap(), &self.peer, lacking);
            self.fetch_more(true)?;
        }
        Ok(())
    }

    /// What plays here sent as `now` (§7.2), as the window last told it; the frame sent.
    fn send_now(&mut self) -> std::io::Result<Value> {
        let (number, playing) = self.inner.playing.lock().unwrap().clone();
        let frame = match &self.here.me {
            Some(me) => live::frame(&self.db, me, playing.as_ref(), &self.inner.config.name, now_ms()).map_err(std::io::Error::other)?,
            None => json!({"t": "now", "sid": null}),
        };
        self.now_sent = Some(number);
        self.now_sent_at = Instant::now();
        self.send(&frame)?;
        Ok(frame)
    }

    /// This device's output latency (§7.1), where it is known and not yet said as it is.
    fn send_latency(&mut self) -> std::io::Result<()> {
        let latency = *self.inner.latency.lock().unwrap();
        match latency {
            Some(ms) if self.latency_sent != Some(ms) => {
                self.latency_sent = Some(ms);
                // Said in the log, for a test with the phone to see it went.
                eprintln!("sync: this computer's output is {ms} ms behind what it hands on, said to the phone");
                self.send(&live::latency_frame(ms))
            }
            _ => Ok(()),
        }
    }

    /// `now` sent where what plays here was told anew, and every five seconds while it plays.
    fn now_due(&mut self) -> std::io::Result<()> {
        let (number, playing) = {
            let kept = self.inner.playing.lock().unwrap();
            (kept.0, kept.1.as_ref().is_some_and(|playing| playing.playing && playing.track.is_some()))
        };
        if self.now_sent != Some(number) || (playing && self.now_sent_at.elapsed() >= Duration::from_millis(live::EVERY_MS as u64)) {
            self.send_now()?;
        }
        Ok(())
    }

    /// The song [sid] here, matched as any sid is (§4).
    fn track_here(&self, sid: &str) -> Option<String> {
        super::songs::track_of(&self.db, &self.here.home, self.here.me.as_ref(), sid).ok().flatten()
    }

    /// The other device's `now`, kept for the window with its song here; its song's cover asked
    /// for by its hash where the song is not here and the picture neither (§7.2 `cover_hash`), for
    /// the strip to show, each once a connection.
    fn their_now(&mut self, said: &Value) -> std::io::Result<()> {
        // The latency said again once the other side listens for it: said as the link opened, it
        // came before the phone's live part was up and was dropped.
        if !self.heard_their_now {
            self.heard_their_now = true;
            self.latency_sent = None;
            self.send_latency()?;
        }
        let now = Now::read(said);
        let track = now.sid.as_deref().and_then(|sid| self.track_here(sid));
        if let Some(hash) = now.cover_hash.as_ref().filter(|_| track.is_none() && now.is_playing())
            && files::picture_uri(&self.here.artwork, hash).is_none()
            && !self.asked.contains(hash)
        {
            self.asked.push(hash.clone());
            let from = files::received_so_far(&self.here.artwork, hash);
            self.send(&json!({"t": "get", "hash": hash, "from": from}))?;
        }
        let mut state = self.inner.state.lock().unwrap();
        let name = state.kept.peer(&self.peer).map(|peer| peer.name.clone()).unwrap_or_default();
        state.theirs.insert(self.peer.clone(), super::server::Theirs { peer: self.peer.clone(), name, now, track });
        drop(state);
        self.inner.tell(Event::Now);
        Ok(())
    }

    /// The other device asks this one to act (§7.3): the window does it, and its next `now`
    /// answers; what is not done here is answered `no`.
    fn asked_to(&mut self, said: &Value) -> std::io::Result<()> {
        let tracks: std::collections::HashMap<String, Option<String>> =
            live::sids_named(said).into_iter().map(|sid| (sid.clone(), self.track_here(&sid))).collect();
        match live::command_of(said, &self.peer, now_ms(), |sid| tracks.get(sid).cloned().flatten()) {
            Ok(command) => {
                self.inner.tell(Event::Asked { peer: self.peer.clone(), command });
                Ok(())
            }
            Err(why) => self.send(&json!({"t": "no", "why": why})),
        }
    }

    /// The other device gave its playing, as asked: its songs found here, told to the window.
    fn handed(&mut self, said: &Value) {
        let now = Now::read(&said["now"]);
        if now.sid.is_none() {
            self.inner.tell(Event::Refused { peer: self.peer.clone(), why: "nothing plays there".into() });
            return;
        }
        let tracks = now.onward().iter().map(|sid| self.track_here(sid)).collect();
        self.inner.tell(Event::Handed(Handed::given(&self.peer, &now, tracks, now_ms())));
    }

    /// These songs of this device's played on the other from [index], at [pos] (§7.3).
    fn play_there(&mut self, tracks: &[String], index: usize, pos: i64) -> std::io::Result<()> {
        let Some(me) = self.here.me.clone() else { return Ok(()) };
        let sids = (|| {
            let work = crate::db::work(&self.db)?;
            let sids = tracks.iter().take(live::WINDOW).map(|track| super::songs::sid_of(&work, &me, track)).collect::<rusqlite::Result<Vec<_>>>()?;
            work.commit()?;
            Ok::<_, rusqlite::Error>(sids)
        })()
        .map_err(std::io::Error::other)?;
        // With when `pos` was true, so that the phone counts the time it spends fetching too (§7.3).
        let at = crate::library::now_ms();
        self.send(&json!({"t": "do", "what": "play.these", "sids": sids, "index": index.min(sids.len().saturating_sub(1)), "pos": pos, "at": at}))
    }

    /// [want] sent (§7.4), its songs by sid, each named with its about before it goes.
    fn want(&mut self, want: &super::linked::Want) -> std::io::Result<()> {
        let Some(me) = self.here.me.clone() else { return Ok(()) };
        let sids = (|| {
            let work = crate::db::work(&self.db)?;
            let sids = want.tracks().iter().take(live::WINDOW).map(|track| super::songs::sid_of(&work, &me, track)).collect::<rusqlite::Result<Vec<_>>>()?;
            work.commit()?;
            Ok::<_, rusqlite::Error>(sids)
        })()
        .map_err(std::io::Error::other)?;
        if !sids.is_empty() && self.heard_have {
            self.send_missing()?;
        }
        self.send(&want.frame(&sids))
    }

    /// The other device's state while linked (§7.4), its songs found here, for the window.
    fn their_linked(&mut self, said: &Value) {
        let sids = live::sids_named(said);
        let tracks: std::collections::HashMap<String, Option<String>> = sids.into_iter().map(|sid| (sid.clone(), self.track_here(&sid))).collect();
        if let Some(linked) = super::linked::Linked::read(said, &self.peer, |sid| tracks.get(sid).cloned().flatten()) {
            self.inner.tell(Event::Linked(linked));
        }
    }

    /// Everything the other side lacks, in batches; true if there was any.
    fn send_missing(&mut self) -> std::io::Result<bool> {
        let mut sent = false;
        loop {
            let missing = log::missing(&self.db, &self.theirs, BATCH).map_err(std::io::Error::other)?;
            if missing.is_empty() {
                return Ok(sent);
            }
            let mut batch = Vec::new();
            let mut bytes = 0;
            for entry in missing {
                let size = serde_json::to_string(&entry).map(|s| s.len()).unwrap_or(0);
                if !batch.is_empty() && bytes + size > BATCH_BYTES {
                    break;
                }
                bytes += size;
                batch.push(entry);
            }
            for entry in &batch {
                let had = self.theirs.entry(entry.d.clone()).or_insert(0);
                *had = (*had).max(entry.s);
            }
            self.send(&json!({"t": "ops", "ops": batch}))?;
            sent = true;
        }
    }

    /// What a batch or a retry changed told to the window; the pictures entries wait for asked
    /// for, each once a connection, from where a broken transfer left off (§8.2).
    fn changed(&mut self, changed: Changed) -> std::io::Result<()> {
        for hash in &changed.pictures {
            if !self.asked.contains(hash) {
                self.asked.push(hash.clone());
                let from = files::received_so_far(&self.here.artwork, hash);
                self.send(&json!({"t": "get", "hash": hash, "from": from}))?;
            }
        }
        if changed.entries > 0 || changed.any() {
            self.inner.tell(Event::Data(changed));
        }
        Ok(())
    }

    /// A picture asked for by its hash (§8.2), sent in chunks from where asked, then `got`; one
    /// not here is answered with `no`.
    fn send_picture(&mut self, said: &Value) -> std::io::Result<()> {
        let hash = said["hash"].as_str().unwrap_or("");
        let from = said["from"].as_u64().unwrap_or(0);
        let Some(bytes) = files::picture_from(&self.here.artwork, hash, from) else {
            return self.send(&json!({"t": "no", "why": "no such picture", "hash": hash}));
        };
        let mut at = from;
        for chunk in bytes.chunks(files::CHUNK) {
            self.send(&json!({"t": "chunk", "hash": hash, "at": at, "data": super::crypto::data_b64(chunk)}))?;
            at += chunk.len() as u64;
        }
        let whole = std::fs::read(files::picture_path(&self.here.artwork, hash)).unwrap_or_default();
        self.send(&json!({"t": "got", "hash": hash, "size": whole.len(), "sha256": super::crypto::sha256_hex(&whole)}))
    }

    /// A page of this device's songs, asked for with `songs?` (§8.1), answered on a thread of
    /// its own: the first gives every song a sid, which reads the end of every file.
    fn answer_songs(&mut self, said: &Value) {
        let Some(me) = self.here.me.clone() else { return };
        let from = said["from"].as_u64().unwrap_or(0) as usize;
        let (writer, database, cache) = (self.writer.clone(), self.inner.config.database.clone(), self.inner.config.library_cache.clone());
        let _ = std::thread::Builder::new().name("sync-songs".into()).spawn(move || {
            let page = crate::db::open(&database).and_then(|db| {
                let _ = db.busy_timeout(Duration::from_secs(10));
                transfer::songs_page(&db, &me, cache.as_deref(), from)
            });
            let answer = page.unwrap_or_else(|error| {
                eprintln!("the songs could not be listed for the phone: {error}");
                json!({"t": "songs", "items": [], "next": null})
            });
            let _ = writer.send(&answer);
        });
    }

    /// A song's file asked for (§8.2), sent on a thread of its own a chunk at a time, the
    /// connection's own frames going out between them; the one being sent before stops.
    fn answer_get(&mut self, said: &Value) {
        if let Some(before) = self.sending.take() {
            before.store(true, Ordering::SeqCst);
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.sending = Some(stop.clone());
        let sid = said["sid"].as_str().unwrap_or("").to_string();
        let from = said["from"].as_u64().unwrap_or(0);
        let file = transfer::song_file(&self.db, &self.here.home, &sid).ok().flatten();
        let writer = self.writer.clone();
        let _ = std::thread::Builder::new().name("sync-send".into()).spawn(move || {
            let sent = match file {
                Some(path) => transfer::send_file(&path, &sid, from, &stop, |said| writer.send(said)),
                None => writer.send(&json!({"t": "no", "sid": sid, "why": "no such song here"})),
            };
            if let Err(error) = sent {
                eprintln!("a song could not be sent to the phone: {error}");
            }
        });
    }

    /// A page of the other device's songs: the next asked for, or once the last is in, what is
    /// not here told to the window.
    fn songs_heard(&mut self, said: &Value) -> std::io::Result<()> {
        let Some(listing) = self.listing.as_mut() else { return Ok(()) };
        let items: Vec<Offered> = said["items"]
            .as_array()
            .map(|items| items.iter().filter_map(|item| serde_json::from_value(item.clone()).ok()).collect())
            .unwrap_or_default();
        listing.extend(items);
        if let Some(next) = said["next"].as_u64() {
            return self.send(&json!({"t": "songs?", "from": next}));
        }
        let offered = self.listing.take().unwrap_or_default();
        let shown = std::mem::take(&mut self.listing_shown);
        let wanted = self.listing_for.take();
        let songs = transfer::lacking(&self.db, &self.here.home, self.here.me.as_ref(), offered);
        if let Err(error) = &songs {
            eprintln!("the phone's songs could not be matched: {error}");
        }
        // The songs waited for, found in the list: fetched by themselves.
        if let (Some(wanted), Ok(lacking)) = (&wanted, &songs) {
            let found: Vec<Offered> = lacking.iter().filter(|song| wanted.contains(&song.sid)).cloned().collect();
            if !found.is_empty() && auto::is_on(&self.db) {
                queue_fetches(&mut self.inner.state.lock().unwrap(), &self.peer, found);
                self.fetch_more(true)?;
            }
        }
        if shown {
            self.inner.tell(Event::Offered { peer: self.peer.clone(), songs: songs.ok() });
        }
        Ok(())
    }

    /// Fetching begun, or what is being fetched counted again where more was added to it.
    fn fetch_more(&mut self, by_itself: bool) -> std::io::Result<()> {
        if self.fetching.is_none() {
            return self.begin_fetching(by_itself);
        }
        let left = self.left_to_fetch();
        if let Some(fetching) = self.fetching.as_mut() {
            let coming = self.coming.as_ref().map(|coming| coming.offered.sid.clone());
            let ahead: Vec<&Offered> = left.iter().filter(|song| Some(&song.sid) != coming.as_ref()).collect();
            fetching.total = fetching.done + fetching.failed + ahead.len() + usize::from(coming.is_some());
            fetching.bytes_total = fetching.bytes
                + self.coming.as_ref().map_or(0, |coming| coming.offered.size)
                + ahead.iter().map(|song| song.size).sum::<u64>();
        }
        self.tell_fetching(true);
        Ok(())
    }

    /// What is asked of this connection from here.
    fn asked(&mut self, ask: Ask) -> std::io::Result<()> {
        match ask {
            Ask::Songs => self.list_songs(),
            Ask::Now => self.now_due(),
            Ask::HandGive => self.send(&json!({"t": "do", "what": "hand.give"})),
            Ask::PlayThere { tracks, index, pos } => self.play_there(&tracks, index, pos),
            Ask::Given => {
                let now = self.send_now()?;
                self.send(&json!({"t": "given", "now": now}))
            }
            Ask::Refuse(why) => self.send(&json!({"t": "no", "why": why})),
            Ask::Latency => self.send_latency(),
            Ask::Do(frame) => self.send(&frame),
            Ask::Want(want) => self.want(&want),
            Ask::Fetch => self.fetch_more(false),
            Ask::Auto => self.want_auto(),
            Ask::Stop => {
                // The part of the song coming is kept: asked for again, it goes on from there.
                self.coming = None;
                self.auto_wanted = false;
                if let Some(mut fetching) = self.fetching.take() {
                    fetching.ended = true;
                    self.inner.tell(Event::Fetching(fetching));
                }
                Ok(())
            }
        }
    }

    /// The songs kept to fetch from this peer: none, or the first asked for.
    fn left_to_fetch(&self) -> Vec<Offered> {
        self.inner.state.lock().unwrap().fetches.get(&self.peer).cloned().unwrap_or_default()
    }

    fn begin_fetching(&mut self, by_itself: bool) -> std::io::Result<()> {
        let left = self.left_to_fetch();
        if left.is_empty() {
            return Ok(());
        }
        self.fetching = Some(Fetching {
            peer: self.peer.clone(),
            auto: by_itself,
            total: left.len(),
            bytes_total: left.iter().map(|song| song.size).sum(),
            ..Fetching::default()
        });
        self.fetch_next()
    }

    /// [song] done with, fetched or not: out of what is left, counted.
    fn fetched(&mut self, song: &Offered, came: bool) {
        let mut state = self.inner.state.lock().unwrap();
        if let Some(left) = state.fetches.get_mut(&self.peer) {
            left.retain(|other| other.sid != song.sid);
            if left.is_empty() {
                state.fetches.remove(&self.peer);
            }
        }
        if !came {
            *state.failures.entry(self.peer.clone()).or_default().entry(song.sid.clone()).or_insert(0) += 1;
        }
        drop(state);
        if let Some(fetching) = self.fetching.as_mut() {
            if came {
                fetching.done += 1;
                fetching.bytes += song.size;
            } else {
                fetching.failed += 1;
                fetching.bytes_total = fetching.bytes_total.saturating_sub(song.size);
            }
        }
    }

    /// Song [song], now the file at [path], bound and what waited for it made real.
    fn arrived(&mut self, song: &Offered, path: &std::path::Path) -> std::io::Result<()> {
        match transfer::bind_received(&self.db, &self.here, song, path) {
            Ok(changed) => {
                self.fetched(song, true);
                self.changed(changed)
            }
            Err(error) => {
                eprintln!("{} could not be bound to its song: {error}", path.display());
                self.fetched(song, false);
                Ok(())
            }
        }
    }

    /// The next song kept to fetch asked for from where its part left off; one already here is
    /// matched at once, one whose path is no place to write is let go. Fetching ends where none
    /// is left.
    fn fetch_next(&mut self) -> std::io::Result<()> {
        loop {
            if self.fetching.is_none() {
                return Ok(());
            }
            let Some(song) = self.left_to_fetch().into_iter().next() else {
                self.coming = None;
                if let Some(mut fetching) = self.fetching.take() {
                    fetching.coming = None;
                    fetching.ended = true;
                    self.inner.tell(Event::Fetching(fetching));
                }
                return Ok(());
            };
            match transfer::landing_of(&self.db, &self.here.home, &song) {
                None => self.fetched(&song, false),
                Some(Landing::Have(path)) => self.arrived(&song, &path)?,
                Some(Landing::Write(target)) => {
                    let part = transfer::part_of(&target);
                    let mut from = transfer::part_len(&part);
                    if from > song.size {
                        let _ = std::fs::remove_file(&part);
                        from = 0;
                    }
                    if let Some(folder) = part.parent()
                        && let Err(error) = std::fs::create_dir_all(folder)
                    {
                        eprintln!("{} could not be made: {error}", folder.display());
                        self.fetched(&song, false);
                        continue;
                    }
                    self.send(&json!({"t": "get", "sid": song.sid, "from": from}))?;
                    if let Some(fetching) = self.fetching.as_mut() {
                        fetching.coming = Some(song.clone());
                    }
                    self.coming = Some(Coming { offered: song, part, again: false });
                    self.tell_fetching(true);
                    return Ok(());
                }
            }
        }
    }

    /// How the fetch goes told to the window: at once where [now], else at most every
    /// [TELL_EVERY].
    fn tell_fetching(&mut self, now: bool) {
        if !now && self.told_at.elapsed() < TELL_EVERY {
            return;
        }
        self.told_at = Instant::now();
        if let Some(fetching) = &self.fetching {
            let mut told = fetching.clone();
            if let Some(coming) = &self.coming {
                told.bytes += transfer::part_len(&coming.part).min(coming.offered.size);
            }
            self.inner.tell(Event::Fetching(told));
        }
    }

    /// Whether [said] is about the song coming.
    fn is_coming(&self, said: &Value) -> bool {
        self.coming.as_ref().is_some_and(|coming| said["sid"] == coming.offered.sid.as_str())
    }

    fn song_chunk(&mut self, said: &Value) -> std::io::Result<()> {
        if !self.is_coming(said) {
            return Ok(());
        }
        let Some(coming) = &self.coming else { return Ok(()) };
        let data = said["data"].as_str().and_then(super::crypto::from_data_b64).unwrap_or_default();
        if let Err(error) = files::write_at(&coming.part, said["at"].as_u64().unwrap_or(0), &data) {
            eprintln!("a song from the phone could not be written: {error}");
        }
        self.tell_fetching(false);
        Ok(())
    }

    fn song_got(&mut self, said: &Value) -> std::io::Result<()> {
        if !self.is_coming(said) {
            return Ok(());
        }
        let Some(coming) = self.coming.take() else { return Ok(()) };
        let (size, sha) = (said["size"].as_u64().unwrap_or(0), said["sha256"].as_str().unwrap_or(""));
        match transfer::put(&self.db, &self.here.home, &coming.offered, &coming.part, size, sha) {
            Ok(path) => self.arrived(&coming.offered, &path)?,
            // It came wrong (a part from before that was another file's): once more, whole.
            Err(_) if !coming.again => {
                self.send(&json!({"t": "get", "sid": coming.offered.sid, "from": 0}))?;
                self.coming = Some(Coming { again: true, ..coming });
                return Ok(());
            }
            Err(why) => {
                eprintln!("{} did not come: {why}", coming.offered.path);
                self.fetched(&coming.offered, false);
            }
        }
        self.fetch_next()
    }

    fn song_refused(&mut self, said: &Value) -> std::io::Result<()> {
        if !self.is_coming(said) {
            return Ok(());
        }
        if let Some(coming) = self.coming.take() {
            eprintln!("the phone did not send {}: {}", coming.offered.path, said["why"]);
            self.fetched(&coming.offered, false);
        }
        self.fetch_next()
    }

    fn even_if_done(&mut self) -> std::io::Result<()> {
        if self.sent_even && self.heard_even {
            self.round = false;
            self.inner.state.lock().unwrap().catching.remove(&self.peer);
            let mut state = self.inner.state.lock().unwrap();
            if let Some(peer) = state.kept.peer_mut(&self.peer) {
                peer.last_sync = Some(now_ms());
            }
            let kept = state.kept.clone();
            drop(state);
            self.inner.save(&kept);
            self.inner.tell(Event::Status);
            // A fetch the phone went away from goes on once caught up again.
            if self.fetching.is_none() {
                self.begin_fetching(false)?;
            }
            // And what is new on the phone since the two met is fetched by itself (§8.2b), by
            // what its abouts say: the phone names its new songs at every sync, so its whole
            // list is no longer asked for after each round.
            self.want_auto()?;
        }
        Ok(())
    }

    fn heard(&mut self, said: Value) -> std::io::Result<()> {
        match said["t"].as_str().unwrap_or("") {
            "have" => {
                // Outside a round, the other side begins catching up again (§6, the open link):
                // this side's have first, then what it lacks and even.
                if !self.round {
                    self.sent_even = false;
                    self.heard_even = false;
                    self.have()?;
                }
                self.theirs = serde_json::from_value(said["v"].clone()).unwrap_or_default();
                self.heard_have = true;
                self.send_missing()?;
                if !self.sent_even {
                    self.send(&json!({"t": "even"}))?;
                    self.sent_even = true;
                    self.even_if_done()?;
                }
            }
            "ops" => {
                let Ok(batch) = serde_json::from_value::<Vec<Entry>>(said["ops"].clone()) else {
                    return self.send(&json!({"t": "bad", "why": "ops that do not read"}));
                };
                match log::new_in(&self.db, &batch).map_err(std::io::Error::other)? {
                    // Nothing taken: where this side stands, so that the other starts again there.
                    Err(log::Gap) => self.have()?,
                    Ok(fresh) => {
                        if auto::brings_new(&self.db, &self.peer, &fresh).unwrap_or(false) {
                            self.auto_wanted = true;
                        }
                        let changed = apply::take(&self.db, &self.here, &fresh).map_err(std::io::Error::other)?;
                        let changed_now = changed;
                        {
                            let mut clock = self.inner.clock.lock().unwrap();
                            for entry in &batch {
                                *clock = clock.seen(entry.clock());
                            }
                        }
                        for entry in &batch {
                            let had = self.theirs.entry(entry.d.clone()).or_insert(0);
                            *had = (*had).max(entry.s);
                        }
                        let held = log::vector(&self.db).map_err(std::io::Error::other)?;
                        self.send(&json!({"t": "ack", "v": held}))?;
                        self.changed(changed_now)?;
                    }
                }
            }
            "ack" => {
                let acked: Vector = serde_json::from_value(said["v"].clone()).unwrap_or_default();
                for (device, seq) in &acked {
                    let had = self.theirs.entry(device.clone()).or_insert(0);
                    *had = (*had).max(*seq);
                }
                let mut state = self.inner.state.lock().unwrap();
                if let Some(peer) = state.kept.peer_mut(&self.peer) {
                    peer.acked = acked;
                }
                let all = state.kept.acked_by_all();
                let kept = state.kept.clone();
                drop(state);
                self.inner.save(&kept);
                let _ = log::compact(&self.db, &all);
            }
            "even" => {
                self.heard_even = true;
                self.even_if_done()?;
            }
            "songs?" => self.answer_songs(&said),
            "songs" => self.songs_heard(&said)?,
            "get" if said["hash"].is_string() => self.send_picture(&said)?,
            "get" if said["sid"].is_string() => self.answer_get(&said),
            "chunk" if said["hash"].is_string() => {
                let hash = said["hash"].as_str().unwrap_or("");
                let data = said["data"].as_str().and_then(super::crypto::from_data_b64).unwrap_or_default();
                if let Err(error) = files::received_chunk(&self.here.artwork, hash, said["at"].as_u64().unwrap_or(0), &data) {
                    eprintln!("a picture from the phone could not be kept: {error}");
                }
            }
            "chunk" if said["sid"].is_string() => self.song_chunk(&said)?,
            "got" if said["hash"].is_string() => {
                let hash = said["hash"].as_str().unwrap_or("");
                if files::received_whole(&self.here.artwork, hash) {
                    // The cover of what the other device plays, come: the strip shows it.
                    let theirs = self.inner.state.lock().unwrap().theirs.get(&self.peer).is_some_and(|t| t.now.cover_hash.as_deref() == Some(hash));
                    if theirs {
                        self.inner.tell(Event::Now);
                    }
                    let changed = apply::retry(&self.db, &self.here).map_err(std::io::Error::other)?;
                    self.changed(changed)?;
                }
            }
            "got" if said["sid"].is_string() => self.song_got(&said)?,
            "no" if said["sid"].is_string() => self.song_refused(&said)?,
            // A picture the phone has not: the entry waits for it.
            "no" if said["hash"].is_string() => {}
            // What this device asked of it (§7.3) not done there.
            "no" => self.inner.tell(Event::Refused { peer: self.peer.clone(), why: said["why"].as_str().unwrap_or("").into() }),
            "now" => self.their_now(&said)?,
            "do" => self.asked_to(&said)?,
            "given" => self.handed(&said),
            "linked" => self.their_linked(&said),
            "ping" => {
                let t1 = now_ms();
                self.send(&json!({"t": "pong", "t0": said["t0"], "t1": t1, "t2": now_ms()}))?;
            }
            // The phone's own output latency (§7.1): the phone puts the two together, not this.
            "latency" => {}
            // Unknown types are ignored, which is how 1.x grows.
            _ => {}
        }
        Ok(())
    }

    /// Entries made here while connected, sent at most every two seconds (§6).
    fn send_new(&mut self) -> std::io::Result<()> {
        if !self.heard_have {
            return Ok(());
        }
        // Listening written here since it was last looked at: the player's, a backup's.
        if self.listened_at.elapsed() >= DEBOUNCE {
            self.listened_at = Instant::now();
            if listens::unlogged(&self.db).unwrap_or(false)
                && let Some(me) = &self.here.me
            {
                listens::log_listening(&self.db, me).map_err(std::io::Error::other)?;
            }
        }
        let held = log::vector(&self.db).map_err(std::io::Error::other)?;
        let unsent = held.iter().any(|(device, seq)| self.theirs.get(device).copied().unwrap_or(0) < *seq);
        if !unsent {
            self.unsent_since = None;
            return Ok(());
        }
        let since = *self.unsent_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= DEBOUNCE {
            self.send_missing()?;
            self.unsent_since = None;
        }
        Ok(())
    }

    /// The connection ended: the file being sent stopped, a fetch under way told as broken off
    /// (what is left goes on when the phone is back).
    fn ended(&mut self) {
        self.inner.state.lock().unwrap().catching.remove(&self.peer);
        if let Some(sending) = self.sending.take() {
            sending.store(true, Ordering::SeqCst);
        }
        if let Some(mut fetching) = self.fetching.take() {
            fetching.ended = true;
            fetching.dropped = true;
            self.inner.tell(Event::Fetching(fetching));
        }
    }
}

/// Numbers each connection, so that one ending forgets only its own way to be asked.
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);

fn catch_up(inner: &Inner, peer: &str, stream: TcpStream, reading: Way, writing: Way) -> std::io::Result<()> {
    let (heard, hearing) = mpsc::channel();
    let reader = stream.try_clone()?;
    let reading_thread = heard.clone();
    std::thread::Builder::new().name("sync-read".into()).spawn(move || read_on(reader, reading, reading_thread))?;
    let connection = CONNECTIONS.fetch_add(1, Ordering::SeqCst);
    inner.state.lock().unwrap().asks.insert(peer.to_string(), (connection, heard));
    let mut exchange = Exchange {
        inner,
        peer: peer.into(),
        db: crate::db::open(&inner.config.database).map_err(std::io::Error::other)?,
        here: inner.here(),
        writer: Writer(Arc::new(Mutex::new((stream, writing)))),
        theirs: Vector::new(),
        heard_have: false,
        sent_even: false,
        heard_even: false,
        round: false,
        unsent_since: None,
        listened_at: Instant::now(),
        asked: Vec::new(),
        sending: None,
        listing: None,
        listing_shown: false,
        listing_for: None,
        starving_asked: false,
        auto_wanted: false,
        fetching: None,
        coming: None,
        told_at: Instant::now(),
        now_sent: None,
        now_sent_at: Instant::now(),
        latency_sent: None,
        heard_their_now: false,
    };
    let _ = exchange.db.busy_timeout(Duration::from_secs(5));
    let outcome = exchange_on(inner, &mut exchange, &hearing);
    exchange.ended();
    let mut state = inner.state.lock().unwrap();
    // A newer connection of the same phone may have put its own in; only this one's goes.
    if state.asks.get(peer).is_some_and(|(number, _)| *number == connection) {
        state.asks.remove(peer);
        // What it played goes with it: nothing to continue from a phone not there.
        if state.theirs.remove(peer).is_some() {
            drop(state);
            inner.tell(Event::Now);
        }
    }
    outcome
}

fn exchange_on(inner: &Inner, exchange: &mut Exchange, hearing: &mpsc::Receiver<Heard>) -> std::io::Result<()> {
    let mut nudged = inner.nudged.load(Ordering::SeqCst);
    // The first meeting: this device's state into the log once (§6), and its listening since.
    if let Some(me) = exchange.here.me.clone() {
        let seeding = seed::once(&exchange.db, &me, &exchange.here.tape_places)
            // The first meeting with this peer kept, for what is new since (§8.2b): at the
            // first seed, or now for a peer paired before the rule.
            .and_then(|_| auto::meet(&exchange.db, &exchange.peer, now_ms()))
            .and_then(|_| listens::log_listening(&exchange.db, &me))
            .and_then(|_| apply::retry(&exchange.db, &exchange.here));
        match seeding {
            Ok(changed) => exchange.changed(changed)?,
            Err(error) => eprintln!("the sync's first meeting could not be seeded: {error}"),
        }
    }
    exchange.have()?;
    // What plays here, at once (§7.2), and how far behind its sound is heard (§7.1).
    exchange.send_now()?;
    exchange.send_latency()?;
    loop {
        if inner.stopped.load(Ordering::SeqCst) {
            return Ok(());
        }
        let now_nudged = inner.nudged.load(Ordering::SeqCst);
        if now_nudged != nudged {
            nudged = now_nudged;
            // Where this side stands and what the other lacks, then even again: the other
            // answers with its own have, what it lacks and its even, and the sync is new.
            exchange.heard_even = false;
            exchange.have()?;
            if exchange.heard_have {
                exchange.send_missing()?;
                exchange.send(&json!({"t": "even"}))?;
                exchange.sent_even = true;
            }
        }
        match hearing.recv_timeout(TICK) {
            Ok(Heard::Said(said)) => exchange.heard(said)?,
            Ok(Heard::Unreadable) => exchange.send(&json!({"t": "bad", "why": "not a JSON object"}))?,
            Ok(Heard::Asked(ask)) => exchange.asked(ask)?,
            Ok(Heard::Closed) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if exchange.auto_wanted && exchange.listing.is_none() && exchange.fetching.is_none() && !exchange.round {
            exchange.want_auto()?;
        }
        exchange.send_new()?;
        exchange.now_due()?;
    }
}

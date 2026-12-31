//! The desktop's end of the sync (docs/sync-protocol.md §1–§3): it listens, the phone connects.
//! A TCP listener on 47123 (or any free port, said in the QR and the announcement), a thread for
//! each connection (session.rs), the pair being shown, the paired devices, and the desktop
//! announced on the home network over mDNS as `_jukebox._tcp`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use socket2::{Domain, Protocol, Socket, Type};

use super::apply::Changed;
use super::live::{Command, Handed, Now, Playing};
use super::session::{Ask, Heard};
use super::transfer::Offered;
use super::device::Kept;
use super::hlc::Hlc;
use super::pairing::{Pending, Qr};

/// The port the phone tries first.
pub const PORT: u16 = 47123;
/// The service the desktop is announced as.
pub const SERVICE: &str = "_jukebox._tcp.local.";

/// Where the sync keeps what it keeps, and how it listens.
#[derive(Clone)]
pub struct Config {
    /// The shared database.
    pub database: PathBuf,
    /// This device and its peers (`sync.json` in the data folder).
    pub kept: PathBuf,
    /// The home folder the songs' folders are written from.
    pub home: PathBuf,
    /// Where pictures are kept by their hash (the app's artwork folder).
    pub artwork: PathBuf,
    /// Where the tapes were left (the app's tape-places.json).
    pub tape_places: PathBuf,
    /// This device's name, as the phone lists it.
    pub name: String,
    /// Where to listen, in order of preference: the first that binds is used. Empty: every
    /// address on 47123, else any free port.
    pub bind: Vec<SocketAddr>,
    /// Whether to announce over mDNS (never in tests: they keep to loopback).
    pub announce: bool,
    /// The library's cache, where the songs' albums are read for the phone (none in a test).
    pub library_cache: Option<PathBuf>,
}

impl Config {
    /// The app's own: its database, its data folder, the home folder, the computer's name.
    pub fn of_the_app() -> Config {
        Config {
            database: crate::places::database(),
            kept: crate::places::data().join("sync.json"),
            home: crate::places::home(),
            artwork: crate::places::artwork(),
            tape_places: crate::places::tape_places(),
            name: super::device::computer_name(),
            bind: Vec::new(),
            announce: true,
            library_cache: Some(crate::places::library_cache()),
        }
    }
}

/// What the window is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The paired devices, a connection or the pair shown changed.
    Status,
    /// Entries were received and made real: plays or settings may read differently.
    Data(Changed),
    /// The songs phone [peer] has that are not here, as asked for (`Server::ask_songs`), in the
    /// order of their paths; none where the phone could not be asked.
    Offered { peer: String, songs: Option<Vec<Offered>> },
    /// How fetching songs from a phone goes (`Server::fetch`).
    Fetching(Fetching),
    /// What a phone plays changed, or it went away (`Server::theirs`).
    Now,
    /// Phone [peer] asks this device to act (§7.3): the window does it, and the answer is the
    /// `now` that follows (`Server::playing_is`); `hand.give` is answered with `Server::given`.
    Asked { peer: String, command: Command },
    /// Phone [peer] gave its playing, as this device asked (`Server::take_over`): played here.
    Handed(Handed),
    /// Phone [peer] would not do what this device asked of it.
    Refused { peer: String, why: String },
    /// Phone [peer]'s state while linked (§7.4), to be followed.
    Linked(super::linked::Linked),
}

/// What a phone connected plays, as its latest `now` said, and its song here, if it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Theirs {
    pub peer: String,
    pub name: String,
    pub now: Now,
    pub track: Option<String>,
}

/// How fetching songs from a phone goes: how many of how many are done, how many could not be,
/// the bytes of the done ones and of the one coming, the song coming, and whether it has ended
/// (all done, stopped, or the phone gone: what is left is fetched when it is back).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fetching {
    pub peer: String,
    pub done: usize,
    pub failed: usize,
    pub total: usize,
    pub bytes: u64,
    pub bytes_total: u64,
    pub coming: Option<Offered>,
    pub ended: bool,
    /// The phone went away before all came.
    pub dropped: bool,
    /// Begun by itself, for songs new since the devices met (§8.2b), not from the page.
    pub auto: bool,
}

/// A device paired, as the page lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerShown {
    pub id: String,
    pub name: String,
    pub last_sync: Option<i64>,
    pub connected: bool,
    /// A round of catching up is under way with it now (Sync now shows it running).
    pub catching_up: bool,
}

/// The pair being shown: the QR's text, the code and how long they have left.
#[derive(Debug, Clone, PartialEq)]
pub struct PairShown {
    pub qr: String,
    pub code: String,
    pub left_s: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub id: String,
    pub name: String,
    pub port: u16,
    pub addresses: Vec<String>,
    pub peers: Vec<PeerShown>,
    pub pair: Option<PairShown>,
}

pub(super) struct State {
    pub kept: Kept,
    pub pending: Option<Pending>,
    /// The open connection of each peer, to be closed when it is removed or the server stops.
    pub open: HashMap<String, TcpStream>,
    /// Where each open connection hears what is asked of it from here.
    pub asks: HashMap<String, (u64, std::sync::mpsc::Sender<Heard>)>,
    /// The songs still to fetch from each peer, kept across connections: a fetch broken off by
    /// the phone going away goes on, from the bytes held, when it is back (§8.2).
    pub fetches: HashMap<String, Vec<Offered>>,
    /// How often each peer's songs failed to come, by sid: one failed twice is left to the page
    /// (§8.2b). Kept while the app runs.
    pub failures: HashMap<String, HashMap<String, u32>>,
    /// The peers a round of catching up is under way with.
    pub catching: std::collections::HashSet<String>,
    /// What each phone connected plays, by its latest `now` (§7.2).
    pub theirs: HashMap<String, Theirs>,
}

pub(super) struct Inner {
    pub config: Config,
    pub state: Mutex<State>,
    /// This device's clock, shared with what is recorded here (`record`).
    pub clock: Arc<Mutex<Hlc>>,
    pub port: u16,
    pub stopped: AtomicBool,
    /// Raised by Sync now: each connection begins catching up again.
    pub nudged: AtomicU64,
    pub told: Box<dyn Fn(Event) + Send + Sync>,
    /// What this device plays, as the window last told it, and a number moved on at each
    /// telling: every connection sends it as `now` when the number moves (§7.2).
    pub playing: Mutex<(u64, Option<Playing>)>,
    /// This device's output latency in ms as the window last told it (§7.1 `latency`), sent by
    /// every connection as it opens and whenever it is told anew.
    pub latency: Mutex<Option<i64>>,
}

impl Inner {
    /// Where what is received is made real, and who logs what matching finds (an alias).
    pub fn here(&self) -> super::apply::Here {
        let config = &self.config;
        super::apply::Here {
            home: config.home.clone(),
            artwork: config.artwork.clone(),
            tape_places: config.tape_places.clone(),
            me: Some(super::Me {
                id: self.state.lock().unwrap().kept.id.clone(),
                clock: self.clock.clone(),
                home: config.home.clone(),
                artwork: config.artwork.clone(),
                database: config.database.clone(),
            }),
        }
    }

    pub fn tell(&self, event: Event) {
        (self.told)(event);
    }

    pub fn save(&self, kept: &Kept) {
        if let Err(error) = kept.write(&self.config.kept) {
            eprintln!("the paired devices could not be kept: {error}");
        }
    }
}

/// The sync, listening.
pub struct Server {
    inner: Arc<Inner>,
    mdns: Option<mdns_sd::ServiceDaemon>,
    /// Wakes the thread that says `hello` (§2) to say it at once; dropped, the thread ends.
    hello: Option<std::sync::mpsc::Sender<()>>,
}

/// Listens where [config] says; [told] hears what changes, from the server's own threads.
pub fn start(config: Config, told: impl Fn(Event) + Send + Sync + 'static) -> std::io::Result<Server> {
    let listener = bind(&config.bind)?;
    let port = listener.local_addr()?.port();
    let kept = Kept::read(&config.kept);
    let clock = super::log::latest_clock(&crate::db::open(&config.database).map_err(std::io::Error::other)?)
        .map_err(std::io::Error::other)?;
    let inner = Arc::new(Inner {
        config: config.clone(),
        state: Mutex::new(State {
            kept,
            pending: None,
            open: HashMap::new(),
            asks: HashMap::new(),
            fetches: HashMap::new(),
            failures: HashMap::new(),
            catching: Default::default(),
            theirs: HashMap::new(),
        }),
        clock: Arc::new(Mutex::new(clock)),
        port,
        stopped: AtomicBool::new(false),
        nudged: AtomicU64::new(0),
        told: Box::new(told),
        playing: Mutex::new((0, None)),
        latency: Mutex::new(None),
    });
    let accepting = inner.clone();
    std::thread::Builder::new().name("sync-listen".into()).spawn(move || {
        for stream in listener.incoming() {
            if accepting.stopped.load(Ordering::SeqCst) {
                break;
            }
            let Ok(stream) = stream else { continue };
            let serving = accepting.clone();
            let _ = std::thread::Builder::new().name("sync-peer".into()).spawn(move || super::session::serve(serving, stream));
        }
    })?;
    let mdns = config.announce.then(|| announce(&inner)).flatten();
    let hello = config.announce.then(|| say_hello(inner.clone()));
    Ok(Server { inner, mdns, hello })
}

/// The first of [wanted] that binds; with none given, every address on 47123, then any free
/// port. `[::]` takes IPv4 as well (`listen`), or is passed over for IPv4 alone.
fn bind(wanted: &[SocketAddr]) -> std::io::Result<TcpListener> {
    let every = |port| {
        [SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port), SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)]
    };
    let tried: Vec<SocketAddr> = if wanted.is_empty() { every(PORT).into_iter().chain(every(0)).collect() } else { wanted.to_vec() };
    let mut last = std::io::Error::other("nowhere to listen");
    for address in tried {
        match listen(address) {
            Ok(listener) => return Ok(listener),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Listens on [address]; on `[::]`, for IPv4 too. Left to itself Windows hears IPv6 alone there
/// (Linux and macOS both), and every phone comes by IPv4: it was refused at the address the QR
/// gave it. A system that will not hear both on one socket fails here, and IPv4 is tried next.
fn listen(address: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(Protocol::TCP))?;
    if address.is_ipv6() && address.ip().is_unspecified() {
        socket.set_only_v6(false)?;
    }
    // As the standard library's own listener: a port just let go of is taken again at once. On
    // Windows the same word would let two programs have it.
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    socket.bind(&address.into())?;
    socket.listen(128)?;
    Ok(socket.into())
}

/// Every address the desktop can be reached at on [port], as `addr:port`: IPv4 first, then
/// IPv6 that needs no interface named (a link-local one would, `%wlan0`, which a phone's is
/// not).
pub fn addresses(port: u16) -> Vec<String> {
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| interface.ip())
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
        .filter(|ip| match ip {
            IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) != 0xfe80,
            IpAddr::V4(_) => true,
        })
        .collect();
    found.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    found.dedup();
    found.into_iter().map(|ip| SocketAddr::new(ip, port).to_string()).collect()
}

/// The desktop announced as `_jukebox._tcp` with its id, name and the protocol's version (§2).
fn announce(inner: &Inner) -> Option<mdns_sd::ServiceDaemon> {
    let daemon = mdns_sd::ServiceDaemon::new().ok()?;
    let id = inner.state.lock().unwrap().kept.id.clone();
    let host = format!("jukebox-{}.local.", &id[..8]);
    let properties = [("id", id.as_str()), ("name", inner.config.name.as_str()), ("v", "1")];
    let service = mdns_sd::ServiceInfo::new(SERVICE, &inner.config.name, &host, "", inner.port, &properties[..])
        .ok()?
        .enable_addr_auto();
    daemon.register(service).ok()?;
    Some(daemon)
}

/// How often the desktop says `hello` while no phone is connected (§2).
const HELLO_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// The `hello` frame (§2): what the mDNS announcement says, as plain JSON.
pub fn hello_frame(id: &str, name: &str, port: u16) -> String {
    serde_json::json!({"t": "hello", "id": id, "name": name, "port": port}).to_string()
}

/// A thread that broadcasts `hello` as it starts, whenever it is woken (the window come to the
/// front) and every 30 s, each time only while a phone is paired and none is connected. The
/// phone only ever connects to the desktop; this tells it, the moment Jukebox opens here, that
/// there is somewhere to connect to ("opening it must try at once").
fn say_hello(inner: Arc<Inner>) -> std::sync::mpsc::Sender<()> {
    let (wake, woken) = std::sync::mpsc::channel::<()>();
    let _ = std::thread::Builder::new().name("sync-hello".into()).spawn(move || loop {
        if inner.stopped.load(Ordering::SeqCst) {
            break;
        }
        let frame = {
            let state = inner.state.lock().unwrap();
            (!state.kept.peers.is_empty() && state.open.is_empty())
                .then(|| hello_frame(&state.kept.id, &inner.config.name, inner.port))
        };
        if let Some(frame) = frame {
            broadcast(frame.as_bytes());
        }
        match woken.recv_timeout(HELLO_EVERY) {
            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    });
    wake
}

/// [bytes] to UDP 47123 on every IPv4 network here: the limited broadcast goes out by the
/// default route only, so each network's own broadcast address as well.
fn broadcast(bytes: &[u8]) {
    let Ok(socket) = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return };
    if socket.set_broadcast(true).is_err() {
        return;
    }
    let mut to = vec![Ipv4Addr::BROADCAST];
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = interface.addr {
            if let Some(at) = v4.broadcast.filter(|_| !v4.ip.is_loopback()) {
                to.push(at);
            }
        }
    }
    to.dedup();
    for at in to {
        let _ = socket.send_to(bytes, (at, PORT));
    }
}

impl Server {
    pub fn port(&self) -> u16 {
        self.inner.port
    }

    /// Says `hello` at once (§2): the window has come to the front.
    pub fn hello(&self) {
        if let Some(wake) = &self.hello {
            let _ = wake.send(());
        }
    }

    /// This device as it logs what is changed here, in the places the server keeps (the app's,
    /// or a test's own).
    pub fn me(&self) -> Option<super::Me> {
        self.inner.here().me
    }

    /// This device's clock, for what is recorded here between connections.
    pub fn clock(&self) -> Arc<Mutex<Hlc>> {
        self.inner.clock.clone()
    }

    pub fn status(&self) -> Status {
        let mut state = self.inner.state.lock().unwrap();
        if state.pending.as_ref().is_some_and(Pending::expired) {
            state.pending = None;
        }
        let addresses = addresses(self.inner.port);
        let pair = state.pending.as_ref().map(|pending| PairShown {
            qr: Qr {
                id: state.kept.id.clone(),
                name: self.inner.config.name.clone(),
                addresses: addresses.clone(),
                secret: pending.qr_secret.to_vec(),
            }
            .text(),
            code: super::pairing::shown(&pending.code),
            left_s: pending.left().as_secs(),
        });
        Status {
            id: state.kept.id.clone(),
            name: self.inner.config.name.clone(),
            port: self.inner.port,
            addresses,
            peers: state
                .kept
                .peers
                .iter()
                .map(|peer| PeerShown {
                    id: peer.id.clone(),
                    name: peer.name.clone(),
                    last_sync: peer.last_sync,
                    connected: state.open.contains_key(&peer.id),
                    catching_up: state.open.contains_key(&peer.id) && state.catching.contains(&peer.id),
                })
                .collect(),
            pair,
        }
    }

    /// A new pair of QR and code to show, the one before forgotten.
    pub fn pair(&self) {
        self.inner.state.lock().unwrap().pending = Some(Pending::new());
        self.inner.tell(Event::Status);
    }

    /// The pair shown put away unused.
    pub fn stop_pairing(&self) {
        self.inner.state.lock().unwrap().pending = None;
        self.inner.tell(Event::Status);
    }

    /// [id] forgotten, its key with it, and its connection closed: it learns on its next
    /// attempt, which is refused without a word (§3.3).
    pub fn remove(&self, id: &str) {
        let mut state = self.inner.state.lock().unwrap();
        state.kept.peers.retain(|peer| peer.id != id);
        self.inner.save(&state.kept);
        if let Some(stream) = state.open.remove(id) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        drop(state);
        self.inner.tell(Event::Status);
    }

    /// Sync now: every connection open catches up again from the start. A phone not connected
    /// catches up when it next connects; the desktop never reaches out (§1).
    pub fn sync_now(&self) {
        let mut state = self.inner.state.lock().unwrap();
        let open: Vec<String> = state.open.keys().cloned().collect();
        state.catching.extend(open);
        drop(state);
        self.inner.nudged.fetch_add(1, Ordering::SeqCst);
        self.inner.tell(Event::Status);
    }

    /// The switch for fetching by itself turned (§8.2b): turned on, each phone connected has its
    /// songs looked at for what is new.
    pub fn auto_fetch_changed(&self) {
        let state = self.inner.state.lock().unwrap();
        for (_, asks) in state.asks.values() {
            let _ = asks.send(Heard::Asked(Ask::Auto));
        }
    }

    /// Asks phone [peer] for its songs (§8.1), told as `Event::Offered` once every page is in
    /// and what is here is left out; false where it is not connected.
    pub fn ask_songs(&self, peer: &str) -> bool {
        self.ask(peer, Ask::Songs)
    }

    /// Fetches [songs] from phone [peer], one at a time (§8.2), told as `Event::Fetching`; what
    /// is not fetched while it is connected is fetched when it is back. Added to what is being
    /// fetched already (by itself, §8.2b). False where it is not connected (the songs are kept
    /// for when it is).
    pub fn fetch(&self, peer: &str, songs: Vec<Offered>) -> bool {
        super::session::queue_fetches(&mut self.inner.state.lock().unwrap(), peer, songs);
        self.ask(peer, Ask::Fetch)
    }

    /// Song [song] fetched from phone [peer] ahead of anything else waiting: it is to be played
    /// here once it has come (§7.3). False where it is not connected.
    pub fn fetch_first(&self, peer: &str, song: Offered) -> bool {
        super::session::queue_fetches_at(&mut self.inner.state.lock().unwrap(), peer, vec![song], true);
        self.ask(peer, Ask::Fetch)
    }

    /// The fetching from [peer] stopped: the song coming is let go where it is (its part kept),
    /// the rest forgotten.
    pub fn stop_fetching(&self, peer: &str) {
        self.inner.state.lock().unwrap().fetches.remove(peer);
        self.ask(peer, Ask::Stop);
    }

    /// What this device plays now (§7.2), sent to every phone connected as `now`: at once, and
    /// every five seconds while it plays. Told after every change, and after doing what a phone
    /// asked, which the `now` answers.
    pub fn playing_is(&self, playing: Option<Playing>) {
        {
            let mut kept = self.inner.playing.lock().unwrap();
            kept.0 += 1;
            kept.1 = playing;
        }
        let state = self.inner.state.lock().unwrap();
        for (_, asks) in state.asks.values() {
            let _ = asks.send(Heard::Asked(Ask::Now));
        }
    }

    /// This device's output latency (§7.1), said to every phone connected now and to each as it
    /// connects. Told where it moved (`live::latency_moved`).
    pub fn latency_is(&self, ms: i64) {
        *self.inner.latency.lock().unwrap() = Some(ms);
        let state = self.inner.state.lock().unwrap();
        for (_, asks) in state.asks.values() {
            let _ = asks.send(Heard::Asked(Ask::Latency));
        }
    }

    /// [command] asked of phone [peer] (§7.3 `do`): what is done here by hand while the two play
    /// together, and `apart`. False where it is not connected or the command is not sent.
    pub fn do_there(&self, peer: &str, command: &super::live::Command) -> bool {
        match super::live::do_frame(command) {
            Some(frame) => self.ask(peer, Ask::Do(frame)),
            None => false,
        }
    }

    /// [want] asked of phone [peer] (§7.4 while linked; `queue.add` from a song's menu at any
    /// time), its songs named by sid first. False where it is not connected.
    pub fn want(&self, peer: &str, want: super::linked::Want) -> bool {
        self.ask(peer, Ask::Want(want))
    }

    /// Phone [peer]'s song [sid], to start linked, is being fetched first (§7.4 the lead).
    pub fn fetching_first(&self, peer: &str, sid: &str) -> bool {
        self.ask(peer, Ask::Do(serde_json::json!({"t": "no", "why": "fetching", "sid": sid})))
    }

    /// Phone [peer]'s song [sid], fetched, is ready to start linked (§7.4 `ready`).
    pub fn ready(&self, peer: &str, sid: &str) -> bool {
        self.ask(peer, Ask::Do(serde_json::json!({"t": "ready", "sid": sid})))
    }

    /// What each phone connected plays, by its latest `now`.
    pub fn theirs(&self) -> Vec<Theirs> {
        let mut theirs: Vec<Theirs> = self.inner.state.lock().unwrap().theirs.values().cloned().collect();
        theirs.sort_by(|a, b| a.peer.cmp(&b.peer));
        theirs
    }

    /// "Continue here" (§7.3): phone [peer] asked to give its playing (`hand.give`), answered
    /// with `given` (`Event::Handed`) or `no` (`Event::Refused`). False where it is not connected.
    pub fn take_over(&self, peer: &str) -> bool {
        self.ask(peer, Ask::HandGive)
    }

    /// "Continue on the phone": [tracks] (this device's songs) played on phone [peer] from
    /// [index], at [pos] ms (`play.these`); this device pauses once the phone's `now` says it
    /// plays. False where it is not connected.
    pub fn play_there(&self, peer: &str, tracks: Vec<String>, index: usize, pos: i64) -> bool {
        self.ask(peer, Ask::PlayThere { tracks, index, pos })
    }

    /// The window paused for phone [peer]'s `hand.give`: the final `now` sent, then `given`
    /// with it (§7.3).
    pub fn given(&self, peer: &str) -> bool {
        self.ask(peer, Ask::Given)
    }

    /// What phone [peer] asked could not be done here: `no {why}`.
    pub fn refuse(&self, peer: &str, why: &str) -> bool {
        self.ask(peer, Ask::Refuse(why.into()))
    }

    /// Phone [peer]'s song [sid] as its about names it, for fetching it before it is played here
    /// (§7.3, "a song the asker lacks").
    pub fn held_song(&self, sid: &str) -> Option<super::transfer::Offered> {
        let db = crate::db::open(&self.inner.config.database).ok()?;
        super::transfer::Offered::held(&db, sid).ok().flatten()
    }

    /// This device's song bound to [sid] now, if any (after a fetch).
    pub fn track_of(&self, sid: &str) -> Option<String> {
        let db = crate::db::open(&self.inner.config.database).ok()?;
        let here = self.inner.here();
        super::songs::track_of(&db, &here.home, here.me.as_ref(), sid).ok().flatten()
    }

    fn ask(&self, peer: &str, ask: Ask) -> bool {
        let state = self.inner.state.lock().unwrap();
        state.asks.get(peer).is_some_and(|(_, asks)| asks.send(Heard::Asked(ask)).is_ok())
    }

    /// The library read again: entries that waited for a song not known here are made real
    /// where it now is, away from the window; what changed is told as any batch's is.
    pub fn songs_known(&self) {
        let inner = self.inner.clone();
        let _ = std::thread::Builder::new().name("sync-retry".into()).spawn(move || {
            let retried = crate::db::open(&inner.config.database).and_then(|db| super::apply::retry(&db, &inner.here()));
            match retried {
                Ok(changed) if changed.any() => inner.tell(Event::Data(changed)),
                Ok(_) => {}
                Err(error) => eprintln!("the sync's waiting entries could not be tried again: {error}"),
            }
        });
    }

    /// Group [group] of settings shared again here (Settings › Sync): what is held of it made
    /// real, or this device's own logged; the keys that changed.
    pub fn rejoined(&self, group: &str) -> Vec<String> {
        let me = self.inner.here().me;
        let joined = crate::db::open(&self.inner.config.database).and_then(|db| match &me {
            Some(me) => super::as_me(me, || super::apply::rejoined(&db, group)),
            None => super::apply::rejoined(&db, group),
        });
        joined.unwrap_or_else(|error| {
            eprintln!("the group {group} could not be joined again: {error}");
            Vec::new()
        })
    }

    /// Stops listening and closes every connection.
    pub fn stop(self) {
        self.inner.stopped.store(true, Ordering::SeqCst);
        for stream in self.inner.state.lock().unwrap().open.values() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        // The listener is blocked in accept: a connection of its own wakes it to see it stopped.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.inner.port))
            .or_else(|_| TcpStream::connect((Ipv6Addr::LOCALHOST, self.inner.port)));
        if let Some(mdns) = self.mdns {
            let _ = mdns.shutdown();
        }
    }
}

#[cfg(test)]
mod hello_tests {
    #[test]
    fn hello_says_what_the_announcement_says() {
        let frame: serde_json::Value = serde_json::from_str(&super::hello_frame("d-1", "Living room PC", 47123)).unwrap();
        assert_eq!(frame, serde_json::json!({"t": "hello", "id": "d-1", "name": "Living room PC", "port": 47123}));
    }

    /// A phone reaches the desktop by IPv4, whatever the system makes of a socket that listens on
    /// IPv6: Windows leaves IPv4 out of it unless told otherwise. IPv6 only where there is any.
    #[test]
    fn a_phone_is_heard_by_ipv4_and_ipv6() {
        use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
        let listener = super::bind(&[]).unwrap();
        let port = listener.local_addr().unwrap().port();
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("heard by IPv4");
        if TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok() {
            TcpStream::connect((Ipv6Addr::LOCALHOST, port)).expect("heard by IPv6");
        }
    }
}

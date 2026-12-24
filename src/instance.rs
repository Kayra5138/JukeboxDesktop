//! One Jukebox at a time for a data folder (an app in the tray is shown, not
//! started again). The first to start holds a lock beside the database for as long as it runs
//! and, once its window is about to open, listens on a port of the machine's own loopback,
//! written beside the lock with a secret; a second start finds the lock held, tells the first
//! what it was given (a song's link on its command line, and the token its launcher gave it for
//! bringing a window to the front) and ends. The lock is the system's own (flock, LockFileEx), let
//! go of by the system when the process ends however it ends, so a crash leaves nothing to clear
//! up. A run kept apart (JUKEBOX_DATA_DIR) has a folder, and so a lock, of its own.
//!
//! A first that does not answer (it had deadlocked,
//! its window frozen, and every start was handed to it and ended). The first's answer comes from
//! its window's event loop, not from the thread that listens, so a frozen window cannot answer;
//! a second start waits [ANSWER] for it. Where none comes, the first is ended, as a crash would end
//! it, and this start takes its place; Chrome's own single instance does the same with a browser
//! that does not answer (ProcessSingleton's KillProcessByLockPath). It is ended only where that is
//! clearly right: on Linux, the process whose number the first wrote, which holds this folder's
//! lock open at that moment, of the same user and the same program; ending it is a crash for it,
//! which the app is made to survive (the database is SQLite's, files are written whole through
//! `.part`). Where it cannot be told for sure (another program, another system), it is left as it
//! is, and this start opens beside it and takes its door, so that later starts come here. A quit
//! asked of one that does not answer (`--quit`) ends it the same way, or does nothing; it never
//! opens anything.
//!
//! Written on the standard library: it locks files everywhere and has a socket everywhere,
//! where a local socket would be a Unix socket here and a named pipe on Windows (a crate's worth,
//! `interprocess`, for one short line a start). The secret keeps another user of the machine
//! from speaking to the port; the file holding it is the user's own to read.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The lock, held by the running app.
const LOCK: &str = "instance.lock";
/// The number of the process that holds it, written as soon as it holds it: a file of its own,
/// since Windows lets no one else read a file locked as this one is.
const PID: &str = "instance.pid";
/// Where it listens and the secret it is spoken to with, written once its window is near.
const DOOR: &str = "instance.json";
/// How long a second start waits for a first that has its door open to answer from its window:
/// longer than any moment the window is busy, short enough that a frozen one is soon past.
pub const ANSWER: Duration = Duration::from_secs(2);
/// How long a second start keeps waiting for a first that holds the lock but has no door yet:
/// it is still starting (reading the library, making its window).
const STARTING: Duration = Duration::from_secs(15);
/// How long the system is given to end a process asked to end, before it is made to.
const ENDING: Duration = Duration::from_secs(2);
/// The most a message may be: a few links.
const MOST: u64 = 64 * 1024;

/// What a second start asks of the first.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Clone)]
pub struct Asked {
    /// What it was given on its command line, its own name left out.
    pub args: Vec<String>,
    /// The token its launcher gave it to bring a window to the front (Wayland's xdg-activation,
    /// `XDG_ACTIVATION_TOKEN`), for the first one's window to come forward with.
    pub token: Option<String>,
}

/// What the desktop entry's Quit action starts the app with (packaging/jukebox-desktop.desktop):
/// the running one is asked to end, as the tray's Quit ends it, and nothing is started where
/// none runs. Plasma's task manager offers an MPRIS player's own Quit only while the player has
/// no window ("Quit should always be there"); an entry's actions always.
pub const QUIT: &str = "--quit";

impl Asked {
    /// What this process was started with.
    pub fn now() -> Asked {
        Asked { args: std::env::args().skip(1).collect(), token: std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty()) }
    }

    /// Whether it asks the app to end ([QUIT]).
    pub fn quits(&self) -> bool {
        self.args.iter().any(|arg| arg == QUIT)
    }
}

#[derive(Serialize, Deserialize)]
struct Door {
    port: u16,
    secret: String,
}

#[derive(Serialize, Deserialize)]
struct Message {
    secret: String,
    #[serde(flatten)]
    asked: Asked,
}

/// How a start went.
pub enum Start {
    /// This is the first: it keeps the lock and listens.
    First(First),
    /// Another holds the lock and was told what this one was asked; this one ends.
    Handed,
}

/// The first start's lock and the port it listens on.
pub struct First {
    /// None where this start opened beside a first that did not answer and could not be ended:
    /// that one still holds it.
    _lock: Option<File>,
    folder: PathBuf,
}

/// The answer a second start waits for, given once the window has taken what it asked.
pub struct Answer {
    stream: TcpStream,
}

impl Answer {
    /// Tells the second start it was heard: it ends.
    pub fn heard(self) {
        let _ = (&self.stream).write_all(b"ok\n");
    }
}

impl First {
    /// Opens the door: hears second starts on a thread of its own for as long as the app runs,
    /// handing each one's ask to [heard] with the [Answer] it waits for. The answer is to be
    /// given where the window is (its event loop), so that a window frozen gives none.
    pub fn listen(self, heard: impl Fn(Asked, Answer) + Send + 'static) -> std::io::Result<()> {
        let First { _lock, folder } = self;
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let secret = secret()?;
        let door = Door { port: listener.local_addr()?.port(), secret: secret.clone() };
        write_private(&folder.join(DOOR), &serde_json::to_string(&door).map_err(std::io::Error::other)?)?;
        std::thread::Builder::new()
            .name("instance".into())
            .spawn(move || {
                // The lock goes with the thread, which lives as long as the process.
                let _lock = _lock;
                for stream in listener.incoming().flatten() {
                    if let Some((asked, answer)) = read(stream, &secret) {
                        heard(asked, answer);
                    }
                }
            })
            .map(|_| ())
    }
}

/// Reads one message: what it asks and the answer it waits for, where it carries the secret.
fn read(stream: TcpStream, secret: &str) -> Option<(Asked, Answer)> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut line = String::new();
    BufReader::new((&stream).take(MOST)).read_line(&mut line).ok()?;
    let message: Message = serde_json::from_str(&line).ok()?;
    if message.secret != secret {
        return None;
    }
    Some((message.asked, Answer { stream }))
}

/// Starts as the first for [folder], or tells the first that holds it already what [asked]; where
/// that one does not answer, ends it if that is clearly right and starts in its place, or else
/// starts beside it (see the module's words). Asked to quit, never starts in its place: what is
/// returned is then only whether one answered.
pub fn claim(folder: &Path, asked: &Asked) -> std::io::Result<Start> {
    std::fs::create_dir_all(folder)?;
    let lock = File::options().create(true).truncate(false).write(true).open(folder.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => first(folder, lock),
        Err(std::fs::TryLockError::WouldBlock) => {
            let error = match hand_over(folder, asked) {
                Ok(()) => return Ok(Start::Handed),
                Err(error) => error,
            };
            eprintln!("the running Jukebox does not answer ({error})");
            if end_holder(folder) {
                eprintln!("it was ended, and this one starts in its place");
                // The system lets go of a lock as the process holding it goes: it is this one's.
                let began = Instant::now();
                loop {
                    match lock.try_lock() {
                        Ok(()) if asked.quits() => return Ok(Start::Handed),
                        Ok(()) => return first(folder, lock),
                        Err(std::fs::TryLockError::WouldBlock) if began.elapsed() < ENDING => {
                            std::thread::sleep(Duration::from_millis(20))
                        }
                        Err(std::fs::TryLockError::WouldBlock) => break,
                        Err(std::fs::TryLockError::Error(error)) => return Err(error),
                    }
                }
            }
            if asked.quits() {
                return Err(error);
            }
            // It holds the lock still: this one opens beside it, and takes its door.
            eprintln!("it was left as it is, and this one opens beside it");
            Ok(Start::First(First { _lock: None, folder: folder.to_path_buf() }))
        }
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

/// This start holds the lock: it says which process it is, and closes the last one's door,
/// to be opened again once its window is near ([First::listen]).
fn first(folder: &Path, lock: File) -> std::io::Result<Start> {
    write_private(&folder.join(PID), &std::process::id().to_string())?;
    match std::fs::remove_file(folder.join(DOOR)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    Ok(Start::First(First { _lock: Some(lock), folder: folder.to_path_buf() }))
}

/// Tells the first start in [folder] what [asked]: waiting for its door while it is still
/// starting, up to [STARTING], then for its window's answer, up to [ANSWER].
fn hand_over(folder: &Path, asked: &Asked) -> std::io::Result<()> {
    let began = Instant::now();
    loop {
        match std::fs::read_to_string(folder.join(DOOR)) {
            Ok(door) => return tell(&door, asked),
            Err(error) if began.elapsed() > STARTING => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn tell(door: &str, asked: &Asked) -> std::io::Result<()> {
    let door: Door = serde_json::from_str(door).map_err(std::io::Error::other)?;
    let began = Instant::now();
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, door.port)), ANSWER)?;
    stream.set_read_timeout(Some(ANSWER.saturating_sub(began.elapsed()).max(Duration::from_millis(1))))?;
    let mut message = serde_json::to_string(&Message { secret: door.secret, asked: asked.clone() }).map_err(std::io::Error::other)?;
    message.push('\n');
    stream.write_all(message.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer)?;
    if answer.trim() == "ok" { Ok(()) } else { Err(std::io::Error::other("the running Jukebox did not answer")) }
}

/// Ends the process that holds [folder]'s lock, where it is clearly the app that wrote its number
/// there ([holder]); says whether it was asked to end.
fn end_holder(folder: &Path) -> bool {
    let Some(pid) = holder(folder) else { return false };
    let ended = |signal: &str| {
        std::process::Command::new("kill")
            .args(["-s", signal, &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    if !ended("TERM") {
        return false;
    }
    // Asked first, as the system asks; a window frozen on a lock may not hear it, and is made to.
    let began = Instant::now();
    while began.elapsed() < ENDING {
        if !holds_lock(pid, folder) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    ended("KILL")
}

/// The number of the process holding [folder]'s lock, where it can be told for sure that it is
/// this app and holds it: the number it wrote, a process of this user (its program readable),
/// the same program as this one, with the lock open. Not this process; on Linux only.
#[cfg(target_os = "linux")]
fn holder(folder: &Path) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(folder.join(PID)).ok()?.trim().parse().ok()?;
    if pid == std::process::id() || !holds_lock(pid, folder) {
        return None;
    }
    let program = |path: PathBuf| path.file_name().map(|name| name.to_string_lossy().trim_end_matches(" (deleted)").to_owned());
    let theirs = program(std::fs::read_link(format!("/proc/{pid}/exe")).ok()?)?;
    let ours = program(std::env::current_exe().ok()?)?;
    (theirs == ours).then_some(pid)
}

#[cfg(not(target_os = "linux"))]
fn holder(_folder: &Path) -> Option<u32> {
    None
}

/// Whether process [pid] has [folder]'s lock open (Linux: its open files, /proc/<pid>/fd).
#[cfg(target_os = "linux")]
fn holds_lock(pid: u32, folder: &Path) -> bool {
    let Ok(lock) = std::fs::canonicalize(folder.join(LOCK)) else { return false };
    let Ok(open) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { return false };
    open.flatten().any(|fd| std::fs::read_link(fd.path()).is_ok_and(|path| path == lock))
}

#[cfg(not(target_os = "linux"))]
fn holds_lock(_pid: u32, _folder: &Path) -> bool {
    false
}

/// Sixteen bytes from the system's own randomness, as hex.
fn secret() -> std::io::Result<String> {
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| std::io::Error::other("no randomness"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Writes [body] to [path], readable by the user alone where the system says who reads what.
fn write_private(path: &Path, body: &str) -> std::io::Result<()> {
    let mut options = File::options();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        // A file left from before keeps the mode it was made with.
        if path.exists() {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    options.open(path)?.write_all(body.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn asked(link: &str) -> Asked {
        Asked { args: vec![link.into()], token: Some("token".into()) }
    }

    /// A first whose window answers at once, telling the test what it heard.
    fn answering(heard: mpsc::Sender<Asked>) -> impl Fn(Asked, Answer) + Send + 'static {
        move |asked, answer| {
            answer.heard();
            heard.send(asked).unwrap();
        }
    }

    /// A first whose window is frozen: it hears, and never answers (the answers kept, so that the
    /// second start is not told no by a closed line either).
    fn frozen() -> impl Fn(Asked, Answer) + Send + 'static {
        let kept = std::sync::Mutex::new(Vec::new());
        move |_, answer| kept.lock().unwrap().push(answer)
    }

    /// Ends the child when the test does, however it does.
    struct Child(std::process::Child);

    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A frozen first in a process of its own (`frozen_process`), its door open.
    fn frozen_child(folder: &Path) -> Child {
        let child = Child(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "instance::tests::frozen_process", "--nocapture", "--test-threads=1"])
                .env("JUKEBOX_INSTANCE_FROZEN", folder)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let began = Instant::now();
        while !folder.join(DOOR).exists() {
            assert!(began.elapsed() < Duration::from_secs(20), "the frozen first opened its door");
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    }

    /// The first start keeps the folder; a second one in it is handed over, and the first hears
    /// what it was asked.
    #[test]
    fn a_second_start_is_handed_to_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        let (heard, hears) = mpsc::channel();
        first.listen(answering(heard)).unwrap();
        let link = "https://jukeboxandroid.github.io/s#abc";
        assert!(matches!(claim(folder.path(), &asked(link)).unwrap(), Start::Handed));
        assert_eq!(hears.recv_timeout(Duration::from_secs(5)).unwrap(), asked(link));
    }

    /// A message without the secret is not heard.
    #[test]
    fn a_stranger_is_not_heard() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        let (heard, hears) = mpsc::channel();
        first.listen(answering(heard)).unwrap();
        let door: Door = serde_json::from_str(&std::fs::read_to_string(folder.path().join(DOOR)).unwrap()).unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        stream.write_all(b"{\"secret\":\"guessed\",\"args\":[\"x\"],\"token\":null}\n").unwrap();
        let mut answer = String::new();
        let _ = BufReader::new(&stream).read_line(&mut answer);
        assert_eq!(answer, "");
        assert!(hears.recv_timeout(Duration::from_millis(300)).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(folder.path().join(DOOR)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// Folders apart are apart: a run kept apart (JUKEBOX_DATA_DIR) is a first of its own.
    #[test]
    fn another_folder_is_another_first() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let _first = claim(one.path(), &Asked::default()).unwrap();
        assert!(matches!(claim(two.path(), &Asked::default()).unwrap(), Start::First(_)));
    }

    /// The child's side of `a_second_process_is_handed_to_the_first`: run by that test as a
    /// process of its own, it starts in the folder it is given, with what it is given to ask,
    /// and says how it went.
    #[test]
    fn second_process() {
        let Some(folder) = std::env::var_os("JUKEBOX_INSTANCE_FOLDER") else { return };
        let given = std::env::var("JUKEBOX_INSTANCE_ASKS").unwrap_or_else(|_| "from the second process".into());
        let start = claim(Path::new(&folder), &asked(&given)).unwrap();
        assert!(matches!(start, Start::Handed), "the second process was handed over");
    }

    /// The desktop entry's Quit is a second start asking the first to end, and is heard as that;
    /// a song's link is not.
    #[test]
    fn a_quit_is_handed_to_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        let (heard, hears) = mpsc::channel();
        first.listen(answering(heard)).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "instance::tests::second_process", "--nocapture", "--test-threads=1"])
            .env("JUKEBOX_INSTANCE_FOLDER", folder.path())
            .env("JUKEBOX_INSTANCE_ASKS", QUIT)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(hears.recv_timeout(Duration::from_secs(5)).unwrap().quits());
        assert!(!asked("https://jukeboxandroid.github.io/s#abc").quits());
    }

    /// The entry the packages and scripts/install-icon.sh write offers Quit, starting the app
    /// with [QUIT], called in each of the app's languages as the tray's menu calls it.
    #[test]
    fn the_desktop_entry_offers_quit_in_every_language() {
        let entry = include_str!("../packaging/jukebox-desktop.desktop");
        assert!(entry.lines().any(|line| line == "Actions=Quit;"));
        let action = &entry[entry.find("[Desktop Action Quit]").expect("a Quit action")..];
        assert!(action.lines().any(|line| line == format!("Exec={{{{exec}}}} {QUIT}")));
        // The tray's word in each of the app's languages, as a desktop entry names them
        // (lang_COUNTRY), English the entry's own.
        let words: serde_json::Value = serde_json::from_str(include_str!("../data/words/desktop.json")).unwrap();
        let quit = words["quit"].as_object().unwrap();
        assert_eq!(quit.len(), 10);
        for (language, said) in quit {
            let locale = match language.as_str() {
                "en" => String::new(),
                "pt-BR" => "[pt_BR]".into(),
                "zh-Hans" => "[zh_CN]".into(),
                other => format!("[{other}]"),
            };
            let line = format!("Name{locale}={}", said.as_str().unwrap());
            assert!(action.lines().any(|l| l == line), "{line} in the entry's Quit");
        }
    }

    /// Two processes, as two starts of the app are: the second, this test binary run again for
    /// `second_process` alone, finds this one holding the folder and is heard by it.
    #[test]
    fn a_second_process_is_handed_to_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        let (heard, hears) = mpsc::channel();
        first.listen(answering(heard)).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "instance::tests::second_process", "--nocapture", "--test-threads=1"])
            .env("JUKEBOX_INSTANCE_FOLDER", folder.path())
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(hears.recv_timeout(Duration::from_secs(5)).unwrap(), asked("from the second process"));
    }

    /// A first whose window does not answer (deadlocked, and the app would not open): a
    /// second start notices within about [ANSWER] and opens. In this process the first cannot be
    /// ended (it is this one), so the second opens beside it and takes its door: a third start is
    /// handed to the second.
    #[test]
    fn a_first_that_does_not_answer_is_opened_beside() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        first.listen(frozen()).unwrap();
        let began = Instant::now();
        let Start::First(second) = claim(folder.path(), &asked("x")).unwrap() else { panic!("the second opens") };
        assert!(began.elapsed() < ANSWER + Duration::from_millis(800), "noticed in {:?}", began.elapsed());
        assert!(second._lock.is_none(), "the frozen one still holds the lock");
        let (heard, hears) = mpsc::channel();
        second.listen(answering(heard)).unwrap();
        assert!(matches!(claim(folder.path(), &asked("third")).unwrap(), Start::Handed));
        assert_eq!(hears.recv_timeout(Duration::from_secs(5)).unwrap(), asked("third"));
    }

    /// A first still starting (the lock held, its window not yet near, no door) is waited for,
    /// longer than a frozen one is.
    #[test]
    fn a_first_still_starting_is_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        let (heard, hears) = mpsc::channel();
        let opening = std::thread::spawn(move || {
            std::thread::sleep(ANSWER + Duration::from_millis(500));
            first.listen(answering(heard)).unwrap();
        });
        let began = Instant::now();
        assert!(matches!(claim(folder.path(), &asked("late")).unwrap(), Start::Handed));
        assert!(began.elapsed() > ANSWER, "it waited");
        assert_eq!(hears.recv_timeout(Duration::from_secs(5)).unwrap(), asked("late"));
        opening.join().unwrap();
    }

    /// The child's side of the frozen-first tests: it starts first in the folder it is given,
    /// opens its door, never answers, and waits to be ended.
    #[test]
    fn frozen_process() {
        let Some(folder) = std::env::var_os("JUKEBOX_INSTANCE_FROZEN") else { return };
        let Start::First(first) = claim(Path::new(&folder), &Asked::default()).unwrap() else { panic!("the frozen one is first") };
        first.listen(frozen()).unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    /// A frozen first in a process of its own, this same program, is ended, and the second start
    /// takes its lock and starts in its place, within about [ANSWER] and the moment it takes to end.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_frozen_first_process_is_ended_and_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let mut child = frozen_child(folder.path());
        let began = Instant::now();
        let Start::First(first) = claim(folder.path(), &asked("x")).unwrap() else { panic!("this start opens") };
        assert!(began.elapsed() < ANSWER + ENDING + Duration::from_secs(1), "in {:?}", began.elapsed());
        assert!(first._lock.is_some(), "with the lock");
        let status = child.0.wait().unwrap();
        assert!(!status.success(), "the frozen one was ended: {status:?}");
        assert_eq!(std::fs::read_to_string(folder.path().join(PID)).unwrap(), std::process::id().to_string());
        assert!(!folder.path().join(DOOR).exists(), "its door is closed until this one's window is near");
    }

    /// Asked to quit, a frozen first is ended too, and nothing is started in its place.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_quit_ends_a_frozen_first() {
        let folder = tempfile::tempdir().unwrap();
        let mut child = frozen_child(folder.path());
        assert!(matches!(claim(folder.path(), &asked(QUIT)).unwrap(), Start::Handed));
        assert!(!child.0.wait().unwrap().success(), "the frozen one was ended");
        // Nobody holds the folder now: the next start is the first.
        assert!(matches!(claim(folder.path(), &Asked::default()).unwrap(), Start::First(_)));
    }

    /// Only the app holding the lock is ended: a number written by something else (this process,
    /// one that does not hold the lock) names nobody.
    #[test]
    #[cfg(target_os = "linux")]
    fn only_the_holder_is_ended() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(_first) = claim(folder.path(), &Asked::default()).unwrap() else { panic!("the first start is the first") };
        assert_eq!(holder(folder.path()), None, "not this process");
        let mut other = Child(std::process::Command::new("sleep").arg("30").spawn().unwrap());
        std::fs::write(folder.path().join(PID), other.0.id().to_string()).unwrap();
        assert_eq!(holder(folder.path()), None, "not one without the lock");
        assert!(other.0.try_wait().unwrap().is_none());
    }
}

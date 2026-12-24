//! Asking a service on the internet, the one way everything here does it (the phone's
//! metadata/http.ts): who is asking, said in the words the services ask for; a request no closer
//! to the one before it than the service allows, whoever asks; a deadline on each; and what went
//! wrong told apart, a refusal from no answer at all. Blocking, with ureq, on the asker's own
//! thread. LRCLIB, MusicBrainz, Apple and ListenBrainz are all asked through here.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Who is asking: the app, its version and where it lives. MusicBrainz and LRCLIB both answer
/// a bare agent with a refusal (the phone says `Jukebox/0.1 ( … )`, USER_AGENT).
pub const USER_AGENT: &str =
    concat!("JukeboxDesktop/", env!("CARGO_PKG_VERSION"), " ( https://github.com/Kayra5138/JukeboxAndroid )");

/// Long enough for a slow line to answer, short enough that a dead one does not hold a lookup
/// up for as long as the system would wait (REQUEST_TIMEOUT_MS).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Why no answer came: the service refused (its status), it could not be reached or did not
/// answer in time, it answered with something that could not be read, or the asking was called
/// off (the phone's httpError, networkError, the unreadable answer and AbortError).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(u16),
    Unreachable,
    Unreadable,
    Stopped,
}

/// A failure with what came with it (the phone's error, which request() hangs these on): the
/// headers of a refusal, where a service says how long to stay away (headerOf), and whether a
/// request that went out ran out of time waiting for its answer, as against one that never
/// reached anybody (networkError's slow, isSlow). A build says "offline" only for the second.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub failure: Failure,
    pub slow: bool,
    headers: Vec<(String, String)>,
}

impl From<Failure> for Failed {
    fn from(failure: Failure) -> Failed {
        Failed { failure, slow: false, headers: Vec::new() }
    }
}

impl Failed {
    /// A refusal and the headers it came with: for a test to answer as a service would.
    pub fn refused(status: u16, headers: &[(&str, &str)]) -> Failed {
        let headers = headers.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        Failed { failure: Failure::Refused(status), slow: false, headers }
    }

    /// A header of the answer a refusal came with, or none (headerOf); named in any case.
    pub fn header_of(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(had, _)| had.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The status a refusal carried, or none where no answer came at all (statusOf).
    pub fn status_of(&self) -> Option<u16> {
        match self.failure {
            Failure::Refused(status) => Some(status),
            _ => None,
        }
    }

    /// Whether it means "ask again later" rather than "no" (isThrottle): a 429. A service whose
    /// limit is said otherwise (Deezer's quota, Apple's 403) turns it into one where it is asked.
    pub fn is_throttle(&self) -> bool {
        self.failure == Failure::Refused(429)
    }

    /// Whether nothing answered: no route, no name, or no answer in time (isNetworkError).
    pub fn is_network(&self) -> bool {
        self.failure == Failure::Unreachable
    }
}

/// [value] as JavaScript's encodeURIComponent writes it into an address, so that what is asked
/// is the phone's address to the letter.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Turns handed out no closer together than a service allows, whoever asks (the phone's
/// pacer): one for each service, held for as long as the app runs.
pub struct Pacer {
    interval: Duration,
    last: Mutex<Option<Instant>>,
}

impl Pacer {
    pub const fn new(interval: Duration) -> Pacer {
        Pacer { interval, last: Mutex::new(None) }
    }

    /// Waits for this service's next turn, unless [stopped] says the asking is called off
    /// first. Counted from when the one before was let go, not from when its answer came.
    pub fn turn(&self, stopped: &dyn Fn() -> bool) -> Result<(), Failure> {
        let mut last = self.last.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(due) = last.map(|at| at + self.interval) {
            while Instant::now() < due {
                if stopped() {
                    return Err(Failure::Stopped);
                }
                std::thread::sleep(due.saturating_duration_since(Instant::now()).min(STEP));
            }
        }
        if stopped() {
            return Err(Failure::Stopped);
        }
        *last = Some(Instant::now());
        Ok(())
    }
}

/// How often a wait looks to see whether it has been called off.
const STEP: Duration = Duration::from_millis(100);

/// Waits [how_long], unless [stopped] says to stop first (the phone's sleep with a signal).
pub fn wait(how_long: Duration, stopped: &dyn Fn() -> bool) -> Result<(), Failure> {
    let until = Instant::now() + how_long;
    while Instant::now() < until {
        if stopped() {
            return Err(Failure::Stopped);
        }
        std::thread::sleep(until.saturating_duration_since(Instant::now()).min(STEP));
    }
    if stopped() { Err(Failure::Stopped) } else { Ok(()) }
}

/// One request, its answer read as JSON within the deadline (the phone's request()): a status
/// other than success is that refusal, no answer is unreachable.
pub fn get_json(url: &str) -> Result<Value, Failure> {
    let body = get(url)?.into_string().map_err(|_| Failure::Unreachable)?;
    serde_json::from_str(&body).map_err(|_| Failure::Unreadable)
}

/// [get_json], or a question in JSON sent with it (the phone's request() with `method: 'POST'`: ListenBrainz takes many ids at once only this way), with what a failure came with kept (the phone's request(), whose
/// errors carry the refusal's headers and whether the deadline ran out): for a service that says
/// in its answer how long to stay away.
pub fn ask_json(url: &str, body: Option<&Value>) -> Result<Value, Failed> {
    let agent = ureq::AgentBuilder::new().timeout(REQUEST_TIMEOUT).user_agent(USER_AGENT).build();
    let asked = match body {
        None => agent.get(url).set("Accept", "application/json").call(),
        Some(body) => agent
            .post(url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json")
            .send_string(&body.to_string()),
    };
    let answer = match asked {
        Ok(answer) => answer,
        Err(ureq::Error::Status(status, answer)) => {
            let headers = answer
                .headers_names()
                .into_iter()
                .filter_map(|name| Some((name.clone(), answer.header(&name)?.to_string())))
                .collect();
            return Err(Failed { failure: Failure::Refused(status), slow: false, headers });
        }
        Err(ureq::Error::Transport(transport)) => {
            return Err(Failed { failure: Failure::Unreachable, slow: timed_out(&transport), headers: Vec::new() });
        }
    };
    let text = answer.into_string().map_err(|error| Failed {
        failure: Failure::Unreachable,
        slow: error.kind() == std::io::ErrorKind::TimedOut,
        headers: Vec::new(),
    })?;
    serde_json::from_str(&text).map_err(|_| Failed::from(Failure::Unreadable))
}

/// Whether a request that failed did so for the deadline running out: ureq says so as an
/// input/output error of that kind somewhere under its own.
fn timed_out(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(at) = cause {
        if at.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::TimedOut) {
            return true;
        }
        cause = at.source();
    }
    false
}

/// One request for a file: a cover's picture, its bytes.
pub fn get_bytes(url: &str, most: u64) -> Result<Vec<u8>, Failure> {
    use std::io::Read;
    let mut bytes = Vec::new();
    get(url)?.into_reader().take(most + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unreachable)?;
    if bytes.len() as u64 > most {
        return Err(Failure::Unreadable);
    }
    Ok(bytes)
}

/// One request for a page a browser would be shown, its text (a Spotify track's page, whose tags
/// say what it is: share/foreign.ts asks with `Accept: text/html`); no more than [most] bytes.
pub fn get_page(url: &str, most: u64) -> Result<String, Failure> {
    use std::io::Read;
    let mut bytes = Vec::new();
    get_as(url, "text/html")?.into_reader().take(most + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unreachable)?;
    if bytes.len() as u64 > most {
        return Err(Failure::Unreadable);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// How many times a picture's address may send the asking on elsewhere (AlbumArtwork.download's
/// `repeat(6)`).
const REDIRECTS: usize = 6;

/// One request for a picture whose every address, the one asked and each it is sent on to, must
/// be one [allowed] takes (AlbumArtwork.download: a picture shown is from a place whose terms are
/// known, and a redirect is no way round that); no more than [most] bytes.
pub fn get_bytes_from(url: &str, most: u64, allowed: &dyn Fn(&url::Url) -> bool) -> Result<Vec<u8>, Failure> {
    get_bytes_walking(url, most, &|at| allowed(at).then(|| at.clone()))
}

/// [get_bytes_from] where each address is first made what may be asked, or refused (Sleeve.hop:
/// a hop over plain http to a place it may be asked of is asked over https instead).
pub fn get_bytes_walking(url: &str, most: u64, hop: &dyn Fn(&url::Url) -> Option<url::Url>) -> Result<Vec<u8>, Failure> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new().timeout(REQUEST_TIMEOUT).user_agent(USER_AGENT).redirects(0).build();
    let mut at = url::Url::parse(url).map_err(|_| Failure::Unreadable)?;
    for _ in 0..REDIRECTS {
        at = hop(&at).ok_or(Failure::Unreadable)?;
        let answer = match agent.get(at.as_str()).call() {
            Ok(answer) => answer,
            Err(ureq::Error::Status(status, _)) => return Err(Failure::Refused(status)),
            Err(ureq::Error::Transport(_)) => return Err(Failure::Unreachable),
        };
        if (300..400).contains(&answer.status()) {
            let to = answer.header("Location").ok_or(Failure::Unreadable)?;
            at = at.join(to).map_err(|_| Failure::Unreadable)?;
            continue;
        }
        let mut bytes = Vec::new();
        answer.into_reader().take(most + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unreachable)?;
        return if bytes.len() as u64 > most { Err(Failure::Unreadable) } else { Ok(bytes) };
    }
    Err(Failure::Unreadable)
}

/// [url] as https: the same host, path and question, a port given for plain http left out (the
/// phone's podcasts/Secure.kt). A podcast's addresses are often plain http, a feed listed years
/// ago or an episode handed on through a counter that says http; nearly every host answers the
/// same over https, and the app sends nothing in the clear.
pub fn secure(url: &url::Url) -> Option<url::Url> {
    let mut secured = url.clone();
    if url.scheme() == "http" {
        let port = url.port().filter(|port| *port != 80);
        secured.set_scheme("https").ok()?;
        secured.set_port(port).ok()?;
    }
    (secured.scheme() == "https").then_some(secured)
}

/// How many times a podcast's address may send the asking on (Secure.open's `repeat(8)`).
pub const SECURE_REDIRECTS: usize = 8;

/// One request for a podcast's feed over https, the address asked and each it is sent on to
/// (Secure.open), within the phone's waits (15 s to connect, 30 s for each read), saying it wants
/// [accept] back; no more than [most] bytes.
pub fn get_secure(url: &str, most: u64, accept: &str) -> Result<Vec<u8>, Failure> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(REQUEST_TIMEOUT)
        .timeout_read(Duration::from_secs(30))
        .user_agent(USER_AGENT)
        .redirects(0)
        .build();
    let mut at = url::Url::parse(url.trim()).map_err(|_| Failure::Unreadable)?;
    for _ in 0..SECURE_REDIRECTS {
        at = secure(&at).ok_or(Failure::Unreadable)?;
        let answer = match agent.get(at.as_str()).set("Accept", accept).call() {
            Ok(answer) => answer,
            Err(ureq::Error::Status(status, _)) => return Err(Failure::Refused(status)),
            Err(ureq::Error::Transport(_)) => return Err(Failure::Unreachable),
        };
        if (300..400).contains(&answer.status()) {
            let to = answer.header("Location").ok_or(Failure::Unreadable)?;
            at = at.join(to).map_err(|_| Failure::Unreadable)?;
            continue;
        }
        if answer.status() != 200 {
            return Err(Failure::Refused(answer.status()));
        }
        let mut bytes = Vec::new();
        answer.into_reader().take(most + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unreachable)?;
        return if bytes.len() as u64 > most { Err(Failure::Unreadable) } else { Ok(bytes) };
    }
    Err(Failure::Unreadable)
}

fn get(url: &str) -> Result<ureq::Response, Failure> {
    get_as(url, "application/json")
}

/// [get], saying it wants [accept] back.
fn get_as(url: &str, accept: &str) -> Result<ureq::Response, Failure> {
    get_as_within(url, accept, REQUEST_TIMEOUT)
}

/// [get_json] with a deadline of its own, for a service waited on for less than the rest: the
/// witness a Discover build can do without (Deezer's ask, with its own AbortController beside
/// request()).
pub fn get_json_within(url: &str, deadline: Duration) -> Result<Value, Failure> {
    let body = get_as_within(url, "application/json", deadline)?.into_string().map_err(|_| Failure::Unreachable)?;
    serde_json::from_str(&body).map_err(|_| Failure::Unreadable)
}

/// [get_as] with [deadline] in place of the usual one.
fn get_as_within(url: &str, accept: &str, deadline: Duration) -> Result<ureq::Response, Failure> {
    let agent = ureq::AgentBuilder::new().timeout(deadline).user_agent(USER_AGENT).build();
    match agent.get(url).set("Accept", accept).call() {
        Ok(answer) => Ok(answer),
        Err(ureq::Error::Status(status, _)) => Err(Failure::Refused(status)),
        Err(ureq::Error::Transport(_)) => Err(Failure::Unreachable),
    }
}

/// How long a large file may go without a byte arriving: the whole of it takes as long as the
/// line needs, a line gone quiet is given up on (OkHttp's read timeout, under the phone's
/// downloads of translation models).
const STALL: Duration = Duration::from_secs(30);

/// A large file on its way: whether the service sent only the part asked for (206), the size it
/// says the whole is, and the body to read in pieces.
pub struct Large {
    pub partial: bool,
    pub total: Option<u64>,
    pub body: Box<dyn std::io::Read + Send + Sync>,
}

/// One request for a large file (a translation model), from byte [range_from] on where that is
/// not the start: read as it comes rather than held, with no deadline for the whole.
pub fn get_large(url: &str, range_from: u64) -> Result<Large, Failure> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(REQUEST_TIMEOUT)
        .timeout_read(STALL)
        .user_agent(USER_AGENT)
        .build();
    let mut asked = agent.get(url);
    if range_from > 0 {
        asked = asked.set("Range", &format!("bytes={range_from}-"));
    }
    let answer = match asked.call() {
        Ok(answer) => answer,
        Err(ureq::Error::Status(status, _)) => return Err(Failure::Refused(status)),
        Err(ureq::Error::Transport(_)) => return Err(Failure::Unreachable),
    };
    let partial = answer.status() == 206;
    let total = if partial {
        answer.header("Content-Range").and_then(|range| range.rsplit('/').next()?.trim().parse().ok())
    } else {
        answer.header("Content-Length").and_then(|length| length.parse().ok())
    };
    Ok(Large { partial, total, body: answer.into_reader() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_as_javascript_does() {
        assert_eq!(encode("a b&c/d?é\"'()*~"), "a%20b%26c%2Fd%3F%C3%A9%22'()*~");
    }

    /// Asked over https whatever the address says, a port of plain http's own left out.
    #[test]
    fn podcasts_are_asked_over_https() {
        let secured = |address: &str| secure(&url::Url::parse(address).unwrap()).map(|u| u.to_string());
        assert_eq!(secured("http://feeds.example.com/talk?x=1").as_deref(), Some("https://feeds.example.com/talk?x=1"));
        assert_eq!(secured("http://feeds.example.com:80/talk").as_deref(), Some("https://feeds.example.com/talk"));
        assert_eq!(secured("http://feeds.example.com:8080/talk").as_deref(), Some("https://feeds.example.com:8080/talk"));
        assert_eq!(secured("https://feeds.example.com/talk").as_deref(), Some("https://feeds.example.com/talk"));
        assert_eq!(secured("ftp://feeds.example.com/talk"), None);
    }

    #[test]
    fn a_stopped_wait_ends_at_once() {
        let started = Instant::now();
        assert_eq!(wait(Duration::from_secs(5), &|| true), Err(Failure::Stopped));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}

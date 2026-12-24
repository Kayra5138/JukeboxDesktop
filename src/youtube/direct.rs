//! A file fetched as it is from its own address, a podcast's episode, before it is named and
//! tagged (the phone's DirectFetch.kt). These are where the way to them gives out part way: a
//! host that sends each fetch to one of its servers, some of which cannot be reached, or a
//! connection that drops a few minutes into an hour of somebody talking. So it is tried again, a
//! few times and a little later each time, from where it got to (a `Range` asked for the rest);
//! and from the address it was given, so that a host which sends it elsewhere may send it
//! somewhere that answers. Every address over https (web::secure).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::failure::{Failure, Trouble};

const TRIES: u32 = 8;
const MOST_REDIRECTS: usize = 8;
/// Past this it is not an episode: four gigabytes, more than any day of talking.
const MOST_BYTES: u64 = 4 << 30;

fn cancelled() -> Trouble {
    Trouble::with(Failure::Failed, "Cancelled")
}

/// How long to wait before try [attempt] + 1: two seconds, four, eight, up to half a minute.
pub fn wait_before(attempt: u32) -> Duration {
    Duration::from_millis((2_000u64 << attempt.min(10)).min(30_000))
}

/// [address] into [target], as far as it goes (DirectFetch.fetch). [progress] is told the share
/// of it here out of a hundred, nought where its length is not known, now and then as it comes
/// and before each try. What was fetched before, the file at [target], is kept and gone on from:
/// a fetch stopped and asked for again carries on.
pub fn fetch(address: &str, target: &Path, stop: &AtomicBool, progress: &dyn Fn(i64)) -> Result<(), Trouble> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    }
    let mut last = Trouble::from(Failure::Network);
    let mut said = 0;
    for attempt in 0..TRIES {
        progress(said);
        if stop.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        match once(address, target, stop, &mut |share| {
            said = share;
            progress(share)
        }) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(trouble) if stop.load(Ordering::SeqCst) => return Err(trouble),
            Err(trouble) if trouble.lasting => return Err(trouble),
            Err(trouble) => last = trouble,
        }
        let until = Instant::now() + wait_before(attempt);
        while Instant::now() < until {
            if stop.load(Ordering::SeqCst) {
                return Err(cancelled());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    Err(last)
}

/// Where an address is asked: over https (and on loopback over plain http, for a test's server).
fn hop(url: &url::Url) -> Option<url::Url> {
    #[cfg(test)]
    if PLAIN.with(|plain| plain.get()) {
        return Some(url.clone());
    }
    crate::web::secure(url)
}

/// One try, from where the file has got to: whether it is all here.
fn once(address: &str, target: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(i64)) -> Result<bool, Trouble> {
    let have = std::fs::metadata(target).map_or(0, |m| m.len());
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(45))
        .user_agent(crate::web::USER_AGENT)
        .redirects(0)
        .build();
    let mut url = url::Url::parse(address.trim()).map_err(|_| Trouble::from(Failure::InvalidVideo))?;
    for _ in 0..MOST_REDIRECTS {
        url = hop(&url).ok_or(Trouble { failure: Failure::InvalidVideo, detail: Some("Not a web address".into()), lasting: true })?;
        let mut asked = agent.get(url.as_str());
        if have > 0 {
            asked = asked.set("Range", &format!("bytes={have}-"));
        }
        let answer = match asked.call() {
            Ok(answer) => answer,
            // Asked for more than there is: what is here is the whole of it.
            Err(ureq::Error::Status(416, _)) if have > 0 => return Ok(true),
            Err(ureq::Error::Status(status, _)) => return Err(super::failure::of_web(crate::web::Failure::Refused(status))),
            Err(ureq::Error::Transport(_)) => return Err(Failure::Network.into()),
        };
        let code = answer.status();
        if (300..400).contains(&code) {
            let to = answer.header("Location").ok_or(Trouble::with(Failure::Network, "Redirect without a place"))?;
            url = url.join(to).map_err(|_| Trouble::from(Failure::Network))?;
            continue;
        }
        // Asked for the rest and given the whole: started again from the top.
        let resumed = code == 206 && have > 0;
        if code != 200 && code != 206 {
            return Err(Trouble::with(Failure::Network, format!("The file answered {code}")));
        }
        let length: Option<u64> = answer.header("Content-Length").and_then(|l| l.parse().ok());
        let whole = if resumed { length.map(|l| l + have) } else { length };
        let mut got = if resumed { have } else { 0 };
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(target)
            .map_err(|e| Trouble { failure: Failure::Failed, detail: Some(e.to_string()), lasting: true })?;
        let mut reader = answer.into_reader();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut said = -1;
        let mut told_at = 0u64;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(cancelled());
            }
            // A connection that broke off: what came is kept, the rest on the next try.
            let read = reader.read(&mut buffer).unwrap_or(0);
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).map_err(|e| Trouble { failure: Failure::Failed, detail: Some(e.to_string()), lasting: true })?;
            got += read as u64;
            // An address that never ends, a live stream given as an episode, is not fetched for hours on end.
            if got > MOST_BYTES {
                return Err(Trouble { failure: Failure::TooLong, detail: Some("Too large to fetch".into()), lasting: true });
            }
            match whole {
                Some(whole) if whole > 0 => {
                    let share = (got * 100 / whole).min(100) as i64;
                    if share != said {
                        said = share;
                        progress(share);
                    }
                }
                // No length to make a share of: told every couple of megabytes all the same.
                _ if got - told_at >= 2 << 20 => {
                    told_at = got;
                    progress(0);
                }
                _ => {}
            }
        }
        out.flush().map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
        // Ended short of what it said it was: the rest on the next try.
        return Ok(whole.is_none_or(|whole| got >= whole));
    }
    Err(Trouble::with(Failure::Network, "Too many redirects"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn waits_longer_each_time() {
        let waits: Vec<u64> = (0..8).map(|n| wait_before(n).as_secs()).collect();
        assert_eq!(waits, [2, 4, 8, 16, 30, 30, 30, 30]);
    }

    /// A file served over loopback in two goes, the first cut short: the second asks for the
    /// rest, and the file is whole. Plain http on loopback stands for the host, which the test
    /// asks at an https address the secure hop makes of it; so it is asked here directly.
    #[test]
    fn carries_on_from_where_it_got_to() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
        let served = body.clone();
        let server = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (turn, stream) in listener.incoming().take(2).enumerate() {
                let mut stream = stream.unwrap();
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..read]).to_string();
                asked.push(request.clone());
                if turn == 0 {
                    // Says it is all of it, sends half, and hangs up.
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", served.len());
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&served[..100_000]).unwrap();
                } else {
                    let from: usize = request.split("bytes=").nth(1).and_then(|r| r.split('-').next()).unwrap().parse().unwrap();
                    let rest = &served[from..];
                    let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(rest).unwrap();
                }
            }
            asked
        });
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("whole.mp3");
        let stop = AtomicBool::new(false);
        let address = format!("http://127.0.0.1:{port}/episode.mp3");
        let shares = std::sync::Mutex::new(Vec::new());
        let first = once_plain(&address, &target, &stop, &mut |s| shares.lock().unwrap().push(s)).unwrap();
        assert!(!first, "cut short, it is not whole");
        assert_eq!(std::fs::metadata(&target).unwrap().len(), 100_000);
        assert!(once_plain(&address, &target, &stop, &mut |s| shares.lock().unwrap().push(s)).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), body);
        let asked = server.join().unwrap();
        assert!(!asked[0].contains("Range"));
        assert!(asked[1].contains("Range: bytes=100000-"), "{}", asked[1]);
        assert_eq!(shares.lock().unwrap().last(), Some(&100));
    }

    /// [once] without the hop to https, for a server on loopback.
    fn once_plain(address: &str, target: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(i64)) -> Result<bool, Trouble> {
        PLAIN.with(|plain| plain.set(true));
        let done = once(address, target, stop, progress);
        PLAIN.with(|plain| plain.set(false));
        done
    }
}

#[cfg(test)]
thread_local! {
    /// A test's server on loopback, asked over plain http.
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

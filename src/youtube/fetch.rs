//! A video's sound fetched to a file, as yt-dlp fetches YouTube's streams on the phone: a piece
//! of ten megabytes at a time (its `http_chunk_size` for YouTube, which serves a whole stream
//! asked for at once at a trickle), the share fetched told as it goes, stopped the moment it is
//! cancelled, and nothing larger than the phone takes (`--max-filesize 300M`).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::failure::{Failure, Trouble};
use super::innertube::Stream;

const PIECE: u64 = 10 << 20;
pub const LARGEST: u64 = 300 << 20;
/// The phone's `--retries 2`: a piece that broke off is asked for again twice.
const RETRIES: usize = 2;

fn cancelled_trouble() -> Trouble {
    Trouble::with(Failure::Failed, "Cancelled")
}

/// Fetches [stream] into [to], telling [progress] the percentage fetched.
pub fn fetch(stream: &Stream, to: &Path, cancelled: &AtomicBool, progress: &dyn Fn(i64)) -> Result<(), Trouble> {
    let total = stream.length.unwrap_or(0);
    if total > LARGEST {
        return Err(Failure::NoAudio.into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(15))
        .user_agent(stream.agent)
        .build();
    let mut out = std::fs::File::create(to).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let mut at = 0u64;
    let mut buffer = vec![0u8; 64 * 1024];
    progress(0);
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(cancelled_trouble());
        }
        let end = if total > 0 { (at + PIECE).min(total) - 1 } else { at + PIECE - 1 };
        let address = format!("{}&range={at}-{end}", stream.url);
        let mut tries = 0;
        let answer = loop {
            match agent.get(&address).call() {
                Ok(answer) => break answer,
                Err(ureq::Error::Status(status, _)) => {
                    eprintln!("downloads: the stream answered {status}");
                    return Err(super::failure::of_web(crate::web::Failure::Refused(status)));
                }
                Err(ureq::Error::Transport(_)) if tries < RETRIES => tries += 1,
                Err(ureq::Error::Transport(_)) => return Err(Failure::Network.into()),
            }
        };
        let mut reader = answer.into_reader();
        let mut got = 0u64;
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Err(cancelled_trouble());
            }
            let count = reader.read(&mut buffer).map_err(|_| Trouble::from(Failure::Network))?;
            if count == 0 {
                break;
            }
            out.write_all(&buffer[..count]).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
            got += count as u64;
            at += count as u64;
            if at > LARGEST {
                return Err(Failure::NoAudio.into());
            }
            if total > 0 {
                progress(((at as f64 / total as f64) * 100.).floor() as i64);
            }
        }
        // A stream whose length was not said ends with a piece shorter than asked for.
        if (total > 0 && at >= total) || (total == 0 && got < PIECE) || got == 0 {
            break;
        }
    }
    if total > 0 && at < total {
        // Ended early on a clean close: a broken stream, which another try may get whole.
        return Err(Failure::Network.into());
    }
    out.flush().map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    progress(100);
    Ok(())
}

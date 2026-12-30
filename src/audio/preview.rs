//! Thirty seconds of a song, played while the song itself is being fetched (the phone's
//! PreviewPlayer.kt and PreviewSource.kt).
//!
//! A player of its own and not the app's, on purpose: the app's player is a queue with a history,
//! what it plays is written down as listened to and shown to the system's media controls. A
//! preview is none of those things. It is the sound of a song arriving, and when the song has
//! arrived it is over. So it is played here, by something that knows of no queue and tells
//! nobody but whoever started it. It takes the speaker as any player does: starting one pauses
//! the app's own player, and the app's player starting stops it (`playing.rs`). Nothing resumes
//! a preview. One at a time: starting another is stopping the one there was.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use super::player::{Event, Fade, Player, Source};

/// Whether a preview may be played from [address] (PreviewSource.checked): https, no port, no
/// name and password, and one of the hosts Deezer really serves previews from,
/// `cdnt-preview.dzcdn.net` and its older spellings `cdns-preview-0.dzcdn.net` …
/// `cdns-preview-f.dzcdn.net`. Nothing else under `dzcdn.net` (the covers are there too, on
/// another host, and are no business of a player), and nothing that only looks like it.
pub fn checked(address: &str) -> Option<url::Url> {
    if address.trim().is_empty() || address.len() > 2000 {
        return None;
    }
    let url = url::Url::parse(address.trim()).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some_and(|p| p != 443) {
        return None;
    }
    let host = regex::Regex::new(r"^cdn[a-z]?-preview(-[0-9a-f]{1,2})?\.dzcdn\.net$").unwrap();
    host.is_match(&url.host_str()?.to_lowercase()).then_some(url)
}

/// What became of a preview, with whose it was (the phone's `onPreview`): `playing` once sound is
/// coming out, `ended` when it ran its length, `failed` when it could not be played, `stopped`
/// when the speaker was taken from it.
pub type Told = Box<dyn Fn(&str, &str) + Send + Sync>;

struct Preview {
    player: Option<Player>,
    /// Whose preview is playing, and the run of it: an event of an earlier one says nothing.
    playing: Option<(String, u64)>,
    told: Option<std::sync::Arc<Told>>,
}

static PREVIEW: LazyLock<Mutex<Preview>> = LazyLock::new(|| Mutex::new(Preview { player: None, playing: None, told: None }));
static RUN: AtomicU64 = AtomicU64::new(0);

/// The largest a preview may be: thirty seconds of an MP3 is half a megabyte.
const LARGEST: u64 = 4 * 1024 * 1024;

fn file(run: u64) -> PathBuf {
    std::env::temp_dir().join(format!("jukebox-preview-{}-{run}.mp3", std::process::id()))
}

/// Whoever is told what becomes of previews: Discover's engine and listening's.
pub fn when_told(told: Told) {
    PREVIEW.lock().unwrap_or_else(|p| p.into_inner()).told = Some(std::sync::Arc::new(told));
}

fn say(id: &str, state: &str) {
    let told = PREVIEW.lock().unwrap_or_else(|p| p.into_inner()).told.clone();
    if let Some(told) = told {
        told(id, state);
    }
}

/// Plays the preview at [address] for the song [id] (start); answers false for an address that is
/// not one previews are played from. It is fetched whole first, half a megabyte, and played from
/// the file; the app's own player is paused by whoever asked (`playing::give_speaker`).
pub fn start(id: &str, address: &str) -> bool {
    let Some(url) = checked(address) else { return false };
    stop();
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    PREVIEW.lock().unwrap_or_else(|p| p.into_inner()).playing = Some((id.to_string(), run));
    let id = id.to_string();
    let _ = std::thread::Builder::new().name("jukebox-preview".into()).spawn(move || {
        // No redirect is followed: a hop to anywhere else is a preview that does not play.
        let fetched = crate::web::get_bytes_from(url.as_str(), LARGEST, &|at| checked(at.as_str()).is_some() && at == &url);
        let path = file(run);
        let ready = fetched.ok().and_then(|bytes| std::fs::write(&path, bytes).ok());
        let mut preview = PREVIEW.lock().unwrap_or_else(|p| p.into_inner());
        if preview.playing.as_ref().map(|(_, r)| *r) != Some(run) {
            let _ = std::fs::remove_file(&path);
            return;
        }
        if ready.is_none() {
            preview.playing = None;
            drop(preview);
            return say(&id, "failed");
        }
        if preview.player.is_none() {
            preview.player = Player::start(heard).ok();
        }
        match preview.player.as_ref() {
            Some(player) => player.play_at(Source::whole(format!("preview:{run}"), path), Fade { ms: 0, equal_power: true }, 0.),
            None => {
                preview.playing = None;
                drop(preview);
                say(&id, "failed");
            }
        }
    });
    true
}

/// What the preview's own player said, told on as the phone's player tells it.
fn heard(event: Event) {
    let mut preview = PREVIEW.lock().unwrap_or_else(|p| p.into_inner());
    let Some((id, run)) = preview.playing.clone() else { return };
    let state = match event {
        Event::At(seconds) if seconds > 0. => {
            // Said once, the first time sound is coming out.
            if preview.playing.as_ref().is_some_and(|(_, r)| *r == run) && SAID.swap(run, Ordering::SeqCst) != run {
                "playing"
            } else {
                return;
            }
        }
        Event::Ended => "ended",
        Event::Failed => "failed",
        _ => return,
    };
    if state != "playing" {
        preview.playing = None;
        let _ = std::fs::remove_file(file(run));
    }
    drop(preview);
    say(&id, state);
}

static SAID: AtomicU64 = AtomicU64::new(0);

/// Stops whatever preview there is (stop). Says nothing: whoever asked knows.
pub fn stop() {
    let mut preview = PREVIEW.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, run)) = preview.playing.take() {
        let _ = std::fs::remove_file(file(run));
    }
    if let Some(player) = preview.player.as_ref() {
        player.pause(Fade { ms: 0, equal_power: true });
    }
}

/// The speaker was taken from the preview (the app's player started): it stops, and says so.
pub fn taken() {
    let id = PREVIEW.lock().unwrap_or_else(|p| p.into_inner()).playing.as_ref().map(|(id, _)| id.clone());
    if let Some(id) = id {
        stop();
        say(&id, "stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_is_played_only_from_where_deezer_serves_them() {
        assert!(checked("https://cdnt-preview.dzcdn.net/api/1/1/a/b/c/0/abc.mp3?hdnea=exp=1").is_some());
        assert!(checked("https://cdns-preview-0.dzcdn.net/stream/c-0abc-1.mp3").is_some());
        assert!(checked("https://cdns-preview-f.dzcdn.net/stream/x.mp3").is_some());
        assert!(checked("https://cdn-images.dzcdn.net/images/cover/x/250x250.jpg").is_none());
        assert!(checked("http://cdnt-preview.dzcdn.net/x.mp3").is_none());
        assert!(checked("https://cdnt-preview.dzcdn.net:8443/x.mp3").is_none());
        assert!(checked("https://a:b@cdnt-preview.dzcdn.net/x.mp3").is_none());
        assert!(checked("https://cdnt-preview.dzcdn.net.example.com/x.mp3").is_none());
        assert!(checked("").is_none());
    }
}

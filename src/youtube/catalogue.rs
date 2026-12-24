//! Who a downloaded song is by and its sleeve, asked of Apple's catalogue before the file is
//! tagged (the phone's DownloadArtwork.resolve): only for a video that says who it is of and
//! which song, in Turkey's store and then America's, an answer taken only where it is that song
//! by that artist (`metadata::matches`); its cover at 600 pixels kept in `album-artwork` as the
//! phone keeps it. Where nothing fits, the video's own picture. Apple is asked six seconds apart
//! at most, as the phone asks it here.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::metadata::{self, Meta};
use crate::web::{self, Pacer};

static APPLE: Pacer = Pacer::new(Duration::from_secs(6));

/// The sleeve kept for the song, if any, after [meta] has had whatever the catalogue confirmed.
pub fn resolve(info: &Value, meta: &mut Meta, video_id: &str, thumbnail: Option<&str>, stopped: &dyn Fn() -> bool) -> Option<PathBuf> {
    if let Some((artist, song)) = metadata::identity(info) {
        for country in ["TR", "US"] {
            if stopped() || APPLE.turn(stopped).is_err() {
                return None;
            }
            let term = super::data::form_encode(&format!("{artist} {song}"));
            let address = format!("https://itunes.apple.com/search?term={term}&entity=song&limit=8&country={country}");
            // Offline or refused: the video's picture, as the phone falls back to it.
            let Ok(answer) = web::get_json(&address) else { break };
            let Some(entries) = answer.get("results").and_then(Value::as_array) else { continue };
            for entry in entries {
                if stopped() {
                    return None;
                }
                if !metadata::apply_catalogue(info, meta, entry) {
                    continue;
                }
                let art = entry.get("artworkUrl100").and_then(Value::as_str).unwrap_or("");
                let large = regex::Regex::new(r"/\d+x\d+bb\.").unwrap().replace(art, "/600x600bb.").to_string();
                if large.is_empty() {
                    continue;
                }
                if let Ok(kept) = crate::covers::artwork::download(&large) {
                    return Some(kept);
                }
            }
        }
    }
    if stopped() {
        return None;
    }
    let fallback = format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg");
    let mut pictures: Vec<String> = thumbnail.filter(|t| t.starts_with("https://")).map(str::to_string).into_iter().collect();
    if !pictures.contains(&fallback) {
        pictures.push(fallback);
    }
    pictures.iter().find_map(|picture| crate::covers::artwork::download(picture).ok())
}

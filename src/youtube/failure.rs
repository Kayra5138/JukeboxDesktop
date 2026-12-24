//! The ways a search or a download goes wrong that there is a sentence for (the phone's
//! Failure.kt): each by the code the phone writes on a job (`errorCode`) and the phone's own
//! sentence for it, in the app's language (`data/words/<id>.json`, `youtube.failures`, read from
//! the phone's string resources); whether the queue tries again by itself, and how soon.

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Verification,
    Unavailable,
    Outdated,
    Network,
    Refused,
    TimedOut,
    Live,
    TooLong,
    NotASong,
    NoAudio,
    Engine,
    InvalidVideo,
    Query,
    VideoLink,
    NotAVideo,
    PlaylistQuery,
    PlaylistLink,
    NoPlaylist,
    Folder,
    QueueFull,
    Batch,
    WaitingWifi,
    Paused,
    Interrupted,
    Stopped,
    Service,
    OpenSearch,
    OpenDiscover,
    RetryDiscover,
    NotHere,
    NoMatch,
    Failed,
}

/// Every failure with its code and the name of its sentence among the phone's strings
/// (`jukebox_youtube_*`, `jukebox_download_*`).
const ALL: &[(Failure, &str, &str)] = &[
    (Failure::Verification, "ERR_YOUTUBE_VERIFICATION", "youtube_verification"),
    (Failure::Unavailable, "ERR_YOUTUBE_UNAVAILABLE", "youtube_unavailable"),
    (Failure::Outdated, "ERR_YOUTUBE_OUTDATED", "youtube_outdated"),
    (Failure::Network, "ERR_YOUTUBE_NETWORK", "youtube_network"),
    (Failure::Refused, "ERR_YOUTUBE_REFUSED", "youtube_refused"),
    (Failure::TimedOut, "ERR_YOUTUBE_TIMED_OUT", "youtube_timed_out"),
    (Failure::Live, "ERR_YOUTUBE_LIVE", "youtube_live"),
    (Failure::TooLong, "ERR_YOUTUBE_TOO_LONG", "youtube_too_long"),
    (Failure::NotASong, "ERR_YOUTUBE_NOT_A_SONG", "youtube_not_a_song"),
    (Failure::NoAudio, "ERR_YOUTUBE_NO_AUDIO", "youtube_no_audio"),
    (Failure::Engine, "ERR_YOUTUBE_ENGINE", "youtube_engine"),
    (Failure::InvalidVideo, "ERR_YOUTUBE_INVALID_VIDEO", "youtube_invalid_video"),
    (Failure::Query, "ERR_YOUTUBE_QUERY", "youtube_query"),
    (Failure::VideoLink, "ERR_YOUTUBE_VIDEO_LINK", "youtube_video_link"),
    (Failure::NotAVideo, "ERR_YOUTUBE_NOT_A_VIDEO", "youtube_not_a_video"),
    (Failure::PlaylistQuery, "ERR_YOUTUBE_PLAYLIST_QUERY", "youtube_playlist_query"),
    (Failure::PlaylistLink, "ERR_YOUTUBE_PLAYLIST_LINK", "youtube_playlist_link"),
    (Failure::NoPlaylist, "ERR_YOUTUBE_NO_PLAYLIST", "youtube_no_playlist"),
    (Failure::Folder, "ERR_DOWNLOAD_FOLDER", "download_folder"),
    (Failure::QueueFull, "ERR_DOWNLOAD_QUEUE_FULL", "download_queue_full"),
    (Failure::Batch, "ERR_DOWNLOAD_BATCH", "download_batch"),
    (Failure::WaitingWifi, "ERR_DOWNLOAD_WAITING_WIFI", "download_waiting_wifi"),
    (Failure::Paused, "ERR_DOWNLOAD_PAUSED", "download_paused"),
    (Failure::Interrupted, "ERR_DOWNLOAD_INTERRUPTED", "download_interrupted"),
    (Failure::Stopped, "ERR_DOWNLOAD_STOPPED", "download_stopped"),
    (Failure::Service, "ERR_DOWNLOAD_SERVICE", "download_service"),
    (Failure::OpenSearch, "ERR_DOWNLOAD_OPEN_SEARCH", "download_open_search"),
    (Failure::OpenDiscover, "ERR_DOWNLOAD_OPEN_DISCOVER", "download_open_discover"),
    (Failure::RetryDiscover, "ERR_DOWNLOAD_RETRY_DISCOVER", "download_retry_discover"),
    (Failure::NotHere, "ERR_DOWNLOAD_NOT_HERE", "download_not_here"),
    (Failure::NoMatch, "ERR_DOWNLOAD_NO_MATCH", "download_no_match"),
    (Failure::Failed, "ERR_DOWNLOAD_FAILED", "download_failed"),
];

/// Whether a job that failed is worth the queue's trying once more by itself, and how soon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Never,
    Soon,
    Later,
}

/// The phone's sentences, English and the app's language, by their names.
#[derive(Deserialize, Default, Clone)]
pub struct Sentences {
    #[serde(default)]
    pub english: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub said: std::collections::HashMap<String, String>,
}

impl Failure {
    fn entry(self) -> &'static (Failure, &'static str, &'static str) {
        ALL.iter().find(|(failure, _, _)| *failure == self).expect("every failure is listed")
    }

    pub fn code(self) -> &'static str {
        self.entry().1
    }

    pub fn of(code: Option<&str>) -> Option<Failure> {
        ALL.iter().find(|(_, known, _)| Some(*known) == code).map(|(failure, _, _)| *failure)
    }

    /// The sentence in English: what the phone writes on a job as `error`, whatever it speaks.
    pub fn english(self) -> String {
        let name = self.entry().2;
        super::words().failures.english.get(name).cloned().unwrap_or_else(|| self.code().to_string())
    }

    /// The sentence in the app's language.
    pub fn said(self) -> String {
        let name = self.entry().2;
        super::words().failures.said.get(name).cloned().unwrap_or_else(|| self.english())
    }

    /// The failure an English sentence was, for a job written before there were codes (saying).
    pub fn saying(sentence: Option<&str>) -> Option<Failure> {
        let sentence = sentence.filter(|s| !s.trim().is_empty())?;
        ALL.iter().map(|(failure, _, _)| *failure).find(|failure| failure.english() == sentence)
    }

    /// Which failures get the one second try (Failure.again): written as a list with no
    /// "anything else", as the phone's is, so that one added later has to be put on a side.
    pub fn again(self) -> Again {
        use Failure::*;
        match self {
            Network | TimedOut | Failed | NoAudio | Interrupted | Stopped | Service | Paused => Again::Soon,
            Refused | Verification => Again::Later,
            Unavailable | Live | TooLong | NotASong | InvalidVideo | NoMatch | Outdated | Engine | WaitingWifi | Query
            | VideoLink | NotAVideo | PlaylistQuery | PlaylistLink | NoPlaylist | Folder | QueueFull | Batch | NotHere
            | OpenSearch | OpenDiscover | RetryDiscover => Again::Never,
        }
    }
}

/// A failure as it happened (Trouble / Failed): which, and for [Failure::Failed] alone, what was
/// said; [lasting] where trying again will not cure it though the failure has no code to say so
/// (the music folder would not take the file).
#[derive(Clone, Debug, PartialEq)]
pub struct Trouble {
    pub failure: Failure,
    pub detail: Option<String>,
    pub lasting: bool,
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Trouble {
        Trouble { failure, detail: None, lasting: false }
    }
}

impl Trouble {
    pub fn with(failure: Failure, detail: impl Into<String>) -> Trouble {
        Trouble { failure, detail: Some(detail.into()), lasting: false }
    }

    pub fn again(&self) -> Again {
        if self.lasting { Again::Never } else { self.failure.again() }
    }

    /// What is written on the job: the detail where there is one, the English sentence else.
    pub fn english(&self) -> String {
        self.detail.clone().unwrap_or_else(|| self.failure.english())
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.english())
    }
}

/// What a request's failure is, as the phone tells the extractor's (failed): no answer is the
/// network, a refusal of 403 or 429 is YouTube saying "not now".
pub fn of_web(failure: crate::web::Failure) -> Trouble {
    use crate::web::Failure as Web;
    match failure {
        Web::Refused(403 | 429) => Failure::Refused.into(),
        Web::Refused(404 | 410) => Failure::Unavailable.into(),
        Web::Refused(status) => Trouble::with(Failure::Failed, format!("HTTP Error {status}")),
        Web::Unreachable => Failure::Network.into(),
        Web::Unreadable => Failure::Outdated.into(),
        Web::Stopped => Trouble::with(Failure::Failed, "Cancelled"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_has_a_code_of_its_own() {
        let mut codes: Vec<&str> = ALL.iter().map(|(_, code, _)| *code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ALL.len());
        for (failure, code, _) in ALL {
            assert_eq!(Failure::of(Some(code)), Some(*failure));
        }
    }

    #[test]
    fn what_is_tried_again_is_the_phones() {
        assert_eq!(Failure::Network.again(), Again::Soon);
        assert_eq!(Failure::Refused.again(), Again::Later);
        assert_eq!(Failure::Unavailable.again(), Again::Never);
        assert_eq!(Trouble { failure: Failure::Failed, detail: None, lasting: true }.again(), Again::Never);
    }
}

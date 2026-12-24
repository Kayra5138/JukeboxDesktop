//! What a click on a song plays (Settings › What plays next › When a song is tapped), the
//! phone's player/tap.ts: the rest of the list as it is shown, the rest of it shuffled, the song
//! and songs like it, or the song alone; by default on Tracks and in the library's search only,
//! the pages of records, lists, artists and folders keeping their own order unless asked.

/// What a tap plays (TapMode), in the order they are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapMode {
    List,
    Shuffled,
    Similar,
    Only,
}

pub const TAP_MODES: [TapMode; 4] = [TapMode::List, TapMode::Shuffled, TapMode::Similar, TapMode::Only];

impl TapMode {
    /// The phone's word for it, which is what the setting keeps.
    pub fn key(self) -> &'static str {
        match self {
            TapMode::List => "list",
            TapMode::Shuffled => "shuffled",
            TapMode::Similar => "similar",
            TapMode::Only => "only",
        }
    }

    /// The setting as it was kept, anything unreadable the list, as the app always was
    /// (tapModeFrom).
    pub fn from(stored: Option<&str>) -> TapMode {
        TAP_MODES.into_iter().find(|mode| Some(mode.key()) == stored).unwrap_or(TapMode::List)
    }
}

/// The queue a tap makes: its songs, where it starts, and whether its first batch of songs like
/// the one tapped is to be picked at once (TapQueue).
#[derive(Debug, Clone, PartialEq)]
pub struct TapQueue<T> {
    pub tracks: Vec<T>,
    pub start: usize,
    pub similar: bool,
}

/// The queue a tap on [list]'s row [index] makes by [mode] (tapQueue); [shuffle] lays out the
/// rest of the list, the app's own spread. A row that is not there is the list from its start.
pub fn tap_queue<T: Clone>(mode: TapMode, list: &[T], index: isize, shuffle: impl FnOnce(Vec<T>) -> Vec<T>) -> TapQueue<T> {
    let Some(tapped) = usize::try_from(index).ok().and_then(|at| list.get(at)).cloned() else {
        return TapQueue { tracks: list.to_vec(), start: 0, similar: false };
    };
    let at = index as usize;
    match mode {
        TapMode::Shuffled => {
            let rest = list.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, t)| t.clone()).collect();
            let mut tracks = vec![tapped];
            tracks.extend(shuffle(rest));
            TapQueue { tracks, start: 0, similar: false }
        }
        TapMode::Similar => TapQueue { tracks: vec![tapped], start: 0, similar: true },
        TapMode::Only => TapQueue { tracks: vec![tapped], start: 0, similar: false },
        TapMode::List => TapQueue { tracks: list.to_vec(), start: at, similar: false },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::next::tests::data;

    /// Every tap the phone worked out, the rest turned round for a shuffle.
    #[test]
    fn plays_a_tap_as_the_phone_does() {
        for case in data()["tap"].as_array().unwrap() {
            let list: Vec<String> = serde_json::from_value(case["list"].clone()).unwrap();
            let mode = TapMode::from(case["mode"].as_str());
            let queue = tap_queue(mode, &list, case["index"].as_i64().unwrap() as isize, |mut rest| {
                rest.reverse();
                rest
            });
            let phone = &case["queue"];
            let tracks: Vec<String> = serde_json::from_value(phone["tracks"].clone()).unwrap();
            assert_eq!(queue, TapQueue { tracks, start: phone["start"].as_u64().unwrap() as usize, similar: phone["similar"] == true }, "{case}");
        }
    }
}

//! The recap's own choices as they are kept (the phone's recapSettings.ts): every one under its
//! `recap:*` key in the shared settings, written the way the phone writes it, so that a choice
//! made on either side is the other's too. `read::choices` reads them for the cards; this is what
//! the page of choices writes: a tray's choice, a switch, a heading written over a card's own, a
//! song or an artist kept off the charts, and everything back as the recap comes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::text::fold_for_match;

/// Each tray of the page: the phone's key and its values in the order the tray shows them.
pub const TRAYS: &[(&str, &[&str])] = &[
    ("colours", &["cover", "palette", "theme"]),
    // The page's order (RecapSettings.tsx), not GROUNDS'.
    ("backdrop", &["gradient", "stripes", "grooves", "wave", "shapes", "dots", "blurred"]),
    ("wall", &["off", "faint", "normal", "strong"]),
    ("rank", &["time", "plays"]),
    ("rows", &["5", "10"]),
    ("time", &["minutes", "hours"]),
    ("size", &["story", "post", "square"]),
];

/// The switches of the page, the later cards' among them (`recapCards`).
pub const SWITCHES: &[&str] = &[
    "photos", "minutes", "plays", "totals", "compare", "daily", "name", "date", "home", "tapes", "first", "obsession", "newFaces", "album",
    "months", "listener",
];

/// Every choice as the recap comes (RECAP_DEFAULTS), and what Reset puts back.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("rank", "time"),
    ("rows", "5"),
    ("time", "minutes"),
    ("plays", "false"),
    ("minutes", "true"),
    ("wall", "normal"),
    ("colours", "cover"),
    ("backdrop", "gradient"),
    ("size", "story"),
    ("tapes", "true"),
    ("totals", "false"),
    ("compare", "false"),
    ("daily", "true"),
    ("photos", "true"),
    ("name", "true"),
    ("date", "true"),
    ("home", "true"),
    ("first", "true"),
    ("obsession", "true"),
    ("newFaces", "true"),
    ("album", "true"),
    ("months", "true"),
    ("listener", "true"),
];

/// The cards whose heading can be written over (HEADED), in the page's order.
pub const HEADED: &[&str] = &["first", "tracks", "obsession", "artists", "newFaces", "album", "genres", "clock", "months", "numbers", "listener"];

/// The setting's own key for [choice].
pub fn key(choice: &str) -> String {
    format!("recap:{choice}")
}

/// What [choice] is as kept ([kept]), or as it comes.
pub fn value_of(choice: &str, kept: Option<&str>) -> String {
    let default = DEFAULTS.iter().find(|(name, _)| *name == choice).map_or("", |(_, value)| value);
    match TRAYS.iter().find(|(name, _)| *name == choice) {
        // A value the tray does not have is the tray's default (choiceSetting).
        Some((_, values)) => kept.filter(|kept| values.contains(kept)).unwrap_or(default).to_string(),
        None => match kept {
            Some("true" | "false") => kept.unwrap_or_default().to_string(),
            _ => default.to_string(),
        },
    }
}

/// Where in its tray [choice]'s value [value] is.
pub fn place_in_tray(choice: &str, value: &str) -> usize {
    TRAYS.iter().find(|(name, _)| *name == choice).and_then(|(_, values)| values.iter().position(|one| *one == value)).unwrap_or(0)
}

/// The value at [place] in [choice]'s tray.
pub fn tray_value(choice: &str, place: usize) -> Option<&'static str> {
    TRAYS.iter().find(|(name, _)| *name == choice).and_then(|(_, values)| values.get(place).copied())
}

/// The headings written over the cards' own, by card, as kept (one JSON object).
pub fn headings_of(kept: Option<&str>) -> BTreeMap<String, String> {
    kept.and_then(|kept| serde_json::from_str(kept).ok()).unwrap_or_default()
}

/// [headings] with [card]'s written as [text], or given back its own where [text] is nothing
/// (setRecapHeading), as kept.
pub fn with_heading(mut headings: BTreeMap<String, String>, card: &str, text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        headings.remove(card);
    } else {
        headings.insert(card.to_string(), text.to_string());
    }
    serde_json::to_string(&headings).unwrap_or_else(|_| "{}".into())
}

/// A song kept off the recap, by id, with what it is called for the page to name it (HiddenSong).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HiddenSong {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
}

/// What is kept off the recap's charts, as the phone keeps it: `{songs, artists}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hidden {
    #[serde(default)]
    pub songs: Vec<HiddenSong>,
    #[serde(default)]
    pub artists: Vec<String>,
}

impl Hidden {
    /// As kept, nothing where nothing or something unreadable is.
    pub fn read(kept: Option<&str>) -> Hidden {
        kept.and_then(|kept| serde_json::from_str::<Value>(kept).ok())
            .map(|value| Hidden {
                songs: serde_json::from_value(value["songs"].clone()).unwrap_or_default(),
                artists: serde_json::from_value(value["artists"].clone()).unwrap_or_default(),
            })
            .unwrap_or_default()
    }

    pub fn kept(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// [song] kept off, unless it is already (hideSong).
    pub fn hide_song(&mut self, song: HiddenSong) {
        if !self.songs.iter().any(|one| one.id == song.id) {
            self.songs.push(song);
        }
    }

    pub fn show_song(&mut self, id: &str) {
        self.songs.retain(|one| one.id != id);
    }

    /// [name] kept off, unless an artist of the same name folded is already (hideArtist).
    pub fn hide_artist(&mut self, name: &str) {
        let folded = fold_for_match(name);
        if !self.artists.iter().any(|one| fold_for_match(one) == folded) {
            self.artists.push(name.to_string());
        }
    }

    pub fn show_artist(&mut self, name: &str) {
        let folded = fold_for_match(name);
        self.artists.retain(|one| fold_for_match(one) != folded);
    }
}

/// Everything Reset writes (resetRecapChoices): every choice as it comes and every heading its
/// own; what is hidden stays hidden, a list somebody made rather than a way of drawing the cards.
pub fn reset() -> Vec<(String, String)> {
    DEFAULTS.iter().map(|(name, value)| (key(name), value.to_string())).chain(std::iter::once((key("headings"), "{}".to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice the phone keeps is one the page can make, and none it does not.
    #[test]
    fn every_choice_is_the_phones() {
        let shared: Value = serde_json::from_str(include_str!("../../data/sync-settings.json")).unwrap();
        let phone: Vec<String> = shared["keys"]
            .as_object()
            .unwrap()
            .keys()
            .filter_map(|key| key.strip_prefix("recap:").map(str::to_string))
            .filter(|key| !["headings", "hidden", "yearOffer"].contains(&key.as_str()))
            .collect();
        let ours: Vec<String> = DEFAULTS.iter().map(|(name, _)| name.to_string()).collect();
        let mut phone_sorted = phone.clone();
        phone_sorted.sort();
        let mut ours_sorted = ours.clone();
        ours_sorted.sort();
        assert_eq!(ours_sorted, phone_sorted);
        for (name, _) in DEFAULTS {
            assert!(TRAYS.iter().any(|(tray, _)| tray == name) || SWITCHES.contains(name), "{name} is on the page");
        }
    }

    #[test]
    fn a_choice_reads_as_the_phone_reads_it() {
        assert_eq!(value_of("wall", Some("strong")), "strong");
        assert_eq!(value_of("wall", Some("loud")), "normal");
        assert_eq!(value_of("photos", None), "true");
        assert_eq!(value_of("photos", Some("no")), "true");
        assert_eq!(value_of("plays", Some("true")), "true");
        assert_eq!(tray_value("backdrop", place_in_tray("backdrop", "blurred")), Some("blurred"));
    }

    #[test]
    fn headings_and_what_is_hidden_are_kept_as_the_phone_keeps_them() {
        let written = with_heading(headings_of(Some(r#"{"tracks":"Mine"}"#)), "clock", "  When  ");
        assert_eq!(headings_of(Some(&written)).get("clock").map(String::as_str), Some("When"));
        let given_back = with_heading(headings_of(Some(&written)), "tracks", "  ");
        assert_eq!(given_back, r#"{"clock":"When"}"#);

        let mut hidden = Hidden::read(Some(r#"{"songs":[{"id":"a","title":"A","artist":null}],"artists":["Şebnem Ferah"]}"#));
        hidden.hide_artist("şebnem ferah");
        hidden.hide_song(HiddenSong { id: "a".into(), title: "A".into(), artist: None });
        assert_eq!((hidden.songs.len(), hidden.artists.len()), (1, 1));
        hidden.show_artist("SEBNEM FERAH");
        hidden.show_song("a");
        assert_eq!(hidden.kept(), r#"{"songs":[],"artists":[]}"#);
        assert_eq!(Hidden::read(Some("not json")), Hidden::default());
    }
}

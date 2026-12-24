//! What the shuffle button over the music plays and what it says (the phone's
//! lists/shuffleSource.ts and shuffleKinds.ts, ported whole): everything, as it always did, or
//! any one list (Favorites, one of the user's, a smart one, one made from the listening), chosen
//! for good under Settings › Library or at the foot of the menu the button opens held, and for
//! once from that menu. Kept as a word (`library:shuffleSource`), so that what it names can go: a
//! list deleted is everything again, and the button says so. What it says beside its icon is the
//! name of what it plays, words of one's own, or nothing (`library:shuffleLabel`). The phone's
//! widget and car play the same; the desktop has neither. Held to the phone's own answers
//! (data/shuffle-source.json, scripts/export-phone.mjs).

use std::collections::{HashMap, HashSet};

use super::auto::{AUTO_LISTS, AutoList};
use crate::library::{self, Track};
use crate::words::LibraryWords;

/// Where the shared settings keep what the button plays and what it says (SETTINGS.shuffleSource,
/// SETTINGS.shuffleLabel).
pub const SOURCE_SETTING: &str = "library:shuffleSource";
pub const LABEL_SETTING: &str = "library:shuffleLabel";

/// What the button plays (ShuffleSource).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShuffleSource {
    All,
    List(i64),
    Auto(AutoList),
}

impl ShuffleSource {
    /// As it is kept (sourceKey): `all`, `list:<id>`, `auto:<id>`.
    pub fn key(self) -> String {
        match self {
            ShuffleSource::All => "all".into(),
            ShuffleSource::List(id) => format!("list:{id}"),
            ShuffleSource::Auto(id) => format!("auto:{}", id.key()),
        }
    }

    /// What was kept as [key] (sourceOfKey); everything for anything else. As the phone reads it:
    /// the word split at its colons and the first two parts taken, a list's id all digits.
    pub fn of_key(key: Option<&str>) -> ShuffleSource {
        let mut parts = key.unwrap_or("").split(':');
        let (kind, id) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        match kind {
            "list" if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => id.parse().map_or(ShuffleSource::All, ShuffleSource::List),
            "auto" => AutoList::of_key(id).map_or(ShuffleSource::All, ShuffleSource::Auto),
            _ => ShuffleSource::All,
        }
    }
}

/// What the button says (ShuffleLabel): the name of what it plays, the user's own words, or
/// nothing beside its icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShuffleLabel {
    Name,
    Words(String),
    Icon,
}

impl ShuffleLabel {
    /// What was kept (labelOfSetting): the name for anything it cannot read, and for words that
    /// are only spaces.
    pub fn of_setting(value: Option<&str>) -> ShuffleLabel {
        let Ok(serde_json::Value::Object(read)) = serde_json::from_str::<serde_json::Value>(value.unwrap_or("")) else { return ShuffleLabel::Name };
        match read.get("mode").and_then(|mode| mode.as_str()) {
            Some("icon") => ShuffleLabel::Icon,
            Some("words") => match read.get("words").and_then(|words| words.as_str()).map(str::trim) {
                Some(words) if !words.is_empty() => ShuffleLabel::Words(words.to_string()),
                _ => ShuffleLabel::Name,
            },
            _ => ShuffleLabel::Name,
        }
    }

    /// As it is kept (setShuffleLabel's JSON.stringify).
    pub fn setting(&self) -> String {
        match self {
            ShuffleLabel::Name => r#"{"mode":"name"}"#.into(),
            ShuffleLabel::Icon => r#"{"mode":"icon"}"#.into(),
            ShuffleLabel::Words(words) => serde_json::json!({ "mode": "words", "words": words }).to_string(),
        }
    }

    /// Its word among the choices (`name`, `words`, `icon`).
    pub fn mode(&self) -> &'static str {
        match self {
            ShuffleLabel::Name => "name",
            ShuffleLabel::Words(_) => "words",
            ShuffleLabel::Icon => "icon",
        }
    }
}

/// Names this side does not keep (ShuffleNames): everything, and the lists made from the
/// listening (by their ids), in the app's language.
#[derive(Debug, Clone)]
pub struct Names {
    pub all: String,
    pub auto: HashMap<String, String>,
}

impl Names {
    /// By the words of the language at [place] (shuffleNamesOf).
    pub fn in_language(place: usize) -> Names {
        let library = crate::words::part_in::<LibraryWords>(place, "library");
        let tab = crate::words::part_in::<crate::words::TabWords>(place, "tab");
        Names {
            all: library.shuffle.everything.clone(),
            auto: AUTO_LISTS.iter().map(|list| (list.key().to_string(), tab.auto.get(list.key()).map(|said| said.name.clone()).unwrap_or_default())).collect(),
        }
    }

    fn auto(&self, id: AutoList) -> String {
        self.auto.get(id.key()).cloned().unwrap_or_default()
    }
}

/// One of the user's lists, as much of it as the button asks about (Playlist).
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: i64,
    pub name: String,
    pub favorites: bool,
    pub smart: bool,
}

/// One thing the button can play (ShuffleChoice), with what it is called and how many songs of
/// the library it holds today; `sort`, what sort of list: all, favorites, list, smart, auto.
#[derive(Debug, Clone, PartialEq)]
pub struct ShuffleChoice {
    pub key: String,
    pub source: ShuffleSource,
    pub name: String,
    pub sort: &'static str,
    pub count: usize,
}

/// What a list holds and what it is called (listMemberIds): none for a list that is no more.
pub type Members<'a> = dyn Fn(ShuffleSource) -> Option<(String, Vec<String>)> + 'a;

/// The songs a list holds, in its order, of those in [by_id]: the library's songs, tapes left out
/// before (songsOf); one put in twice is there twice.
fn songs_of<'a>(ids: &[String], by_id: &HashMap<&str, &'a Track>) -> Vec<&'a Track> {
    ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect()
}

/// The library's songs among [music], the tapes under [root] left out.
fn songs<'a>(music: &'a [Track], root: &str) -> Vec<&'a Track> {
    music.iter().filter(|track| !library::is_tape(&track.folder, root)).collect()
}

/// Everything the button can play, in the order the menu shows them (shuffleChoices):
/// everything, Favorites (where it is shown), the user's lists as [lists] has them (most recently
/// touched first), then those made from the listening. A list with none of the library's songs
/// in it today is left out, there being nothing to shuffle. Everything is counted without what
/// is set aside ([aside]).
pub fn shuffle_choices(music: &[Track], root: &str, names: &Names, favorites_shown: bool, lists: &[Listed], aside: &HashSet<String>, members: &Members) -> Vec<ShuffleChoice> {
    let songs = songs(music, root);
    let by_id: HashMap<&str, &Track> = songs.iter().map(|track| (track.id.as_str(), *track)).collect();
    let everything = songs.iter().filter(|track| !aside.contains(&track.id)).count();
    let mut choices = vec![ShuffleChoice { key: "all".into(), source: ShuffleSource::All, name: names.all.clone(), sort: "all", count: everything }];
    let ordered = lists.iter().filter(|list| list.favorites && favorites_shown).chain(lists.iter().filter(|list| !list.favorites));
    for list in ordered {
        let source = ShuffleSource::List(list.id);
        let count = members(source).map_or(0, |(_, ids)| songs_of(&ids, &by_id).len());
        if count == 0 {
            continue;
        }
        let sort = if list.favorites {
            "favorites"
        } else if list.smart {
            "smart"
        } else {
            "list"
        };
        choices.push(ShuffleChoice { key: source.key(), source, name: list.name.clone(), sort, count });
    }
    for id in AUTO_LISTS {
        let source = ShuffleSource::Auto(id);
        let count = members(source).map_or(0, |(_, ids)| songs_of(&ids, &by_id).len());
        if count > 0 {
            choices.push(ShuffleChoice { key: source.key(), source, name: names.auto(id), sort: "auto", count });
        }
    }
    choices
}

/// The songs [wanted] holds of [music], to be shuffled, what it is called, and whether it is
/// gone (shuffleTracks): everything, and gone, for a list that is no more or has none of them
/// now. Everything is everything but what has been set aside ([aside]); a list is what is in it,
/// whatever has been set aside, since somebody put it there.
pub fn shuffle_tracks(wanted: ShuffleSource, music: &[Track], root: &str, names: &Names, aside: &HashSet<String>, members: &Members) -> (Vec<Track>, String, bool) {
    let songs = songs(music, root);
    let everything = || songs.iter().filter(|track| !aside.contains(&track.id)).map(|track| (*track).clone()).collect::<Vec<_>>();
    if wanted == ShuffleSource::All {
        return (everything(), names.all.clone(), false);
    }
    let by_id: HashMap<&str, &Track> = songs.iter().map(|track| (track.id.as_str(), *track)).collect();
    match members(wanted) {
        Some((name, ids)) => {
            let tracks: Vec<Track> = songs_of(&ids, &by_id).into_iter().cloned().collect();
            if tracks.is_empty() { (everything(), names.all.clone(), true) } else { (tracks, name, false) }
        }
        None => (everything(), names.all.clone(), true),
    }
}

/// What [wanted] is called today, without gathering its songs (sourceName): none for a list that
/// is no more.
pub fn source_name(wanted: ShuffleSource, names: &Names, lists: &[Listed]) -> Option<String> {
    match wanted {
        ShuffleSource::All => Some(names.all.clone()),
        ShuffleSource::Auto(id) => Some(names.auto(id)),
        ShuffleSource::List(id) => lists.iter().find(|list| list.id == id).map(|list| list.name.clone()),
    }
}

/// What the button says as [label] has it for [wanted], called [name] (shuffleWordsFor): beside
/// its icon, none for the icon alone; and what it does in words, for a screen reader. Everything
/// says "Shuffle all", as it always did; anything else, its name.
pub fn shuffle_words_for(words: &LibraryWords, wanted: ShuffleSource, label: &ShuffleLabel, name: &str) -> (Option<String>, String) {
    let spoken = if wanted == ShuffleSource::All { words.shuffle_all.clone() } else { crate::words::put(&words.shuffle.spoken, &[("name", name)]) };
    match label {
        ShuffleLabel::Icon => (None, spoken),
        ShuffleLabel::Words(own) => (Some(own.clone()), own.clone()),
        ShuffleLabel::Name => (Some(if wanted == ShuffleSource::All { words.shuffle_all.clone() } else { name.to_string() }), spoken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/shuffle-source.json")).expect("data/shuffle-source.json reads")
    }

    fn music(data: &Value) -> Vec<Track> {
        data["music"]
            .as_array()
            .unwrap()
            .iter()
            .map(|song| Track {
                genre: None,
                id: song["id"].as_str().unwrap().into(),
                folder: song["folder"].as_str().unwrap().into(),
                title: song["title"].as_str().unwrap().into(),
                artist: song["artist"].as_str().map(String::from),
                path: Default::default(),
                filename: String::new(),
                album: None,
                album_artist: None,
                track: None,
                duration_sec: 0.,
                size: 0,
                modified: 0,
                added_at: 0,
                disc: None,
                year: None,
            })
            .collect()
    }

    fn lists(data: &Value) -> Vec<Listed> {
        data["lists"]
            .as_array()
            .unwrap()
            .iter()
            .map(|list| Listed {
                id: list["id"].as_i64().unwrap(),
                name: list["name"].as_str().unwrap().into(),
                favorites: list["kind"] == "favorites",
                smart: list["kind"] == "smart",
            })
            .collect()
    }

    fn names(data: &Value) -> Names {
        Names {
            all: data["names"]["all"].as_str().unwrap().into(),
            auto: data["names"]["auto"].as_object().unwrap().iter().map(|(id, name)| (id.clone(), name.as_str().unwrap().into())).collect(),
        }
    }

    /// What each list holds, as the phone's run was answered: a list that is no more is none.
    fn members(data: &Value) -> impl Fn(ShuffleSource) -> Option<(String, Vec<String>)> + '_ {
        let lists = lists(data);
        let names = names(data);
        move |source| {
            let held = |key: String| data["held"][&key].as_array().map(|ids| ids.iter().map(|id| id.as_str().unwrap().to_string()).collect()).unwrap_or_default();
            match source {
                ShuffleSource::Auto(id) => Some((names.auto(id), held(source.key()))),
                ShuffleSource::List(id) => lists.iter().find(|list| list.id == id).map(|list| (list.name.clone(), held(source.key()))),
                ShuffleSource::All => None,
            }
        }
    }

    fn set(value: &Value) -> HashSet<String> {
        value.as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
    }

    /// Everything the button offers, with its counts, as the phone offers it: with Favorites
    /// shown and not, with songs set aside and not.
    #[test]
    fn offers_what_the_phone_offers() {
        let data = data();
        let (music, lists, names, members) = (music(&data), lists(&data), names(&data), members(&data));
        let root = data["root"].as_str().unwrap();
        for case in data["choices"].as_array().unwrap() {
            let made = shuffle_choices(&music, root, &names, case["favorites"].as_bool().unwrap(), &lists, &set(&case["aside"]), &members);
            let wanted: Vec<(String, String, String, u64)> = case["choices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|choice| (choice["key"].as_str().unwrap().into(), choice["name"].as_str().unwrap().into(), choice["sort"].as_str().unwrap().into(), choice["count"].as_u64().unwrap()))
                .collect();
            let got: Vec<(String, String, String, u64)> = made.iter().map(|choice| (choice.key.clone(), choice.name.clone(), choice.sort.to_string(), choice.count as u64)).collect();
            assert_eq!(got, wanted, "{case}");
            assert!(made.iter().all(|choice| choice.key == choice.source.key()));
        }
    }

    /// The songs each choice plays, what it is called and whether it was gone, as the phone has
    /// them: tapes never, what is set aside not in everything but in a list it was put in.
    #[test]
    fn plays_what_the_phone_plays() {
        let data = data();
        let (music, names, members) = (music(&data), names(&data), members(&data));
        let root = data["root"].as_str().unwrap();
        for case in data["tracks"].as_array().unwrap() {
            let wanted = ShuffleSource::of_key(case["wanted"].as_str());
            let (tracks, name, gone) = shuffle_tracks(wanted, &music, root, &names, &set(&case["aside"]), &members);
            let ids: Vec<&str> = tracks.iter().map(|track| track.id.as_str()).collect();
            let phone: Vec<&str> = case["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
            assert_eq!(ids, phone, "{case}");
            assert_eq!(name, case["name"].as_str().unwrap(), "{case}");
            assert_eq!(gone, case["gone"].as_bool().unwrap(), "{case}");
        }
        for pair in data["names_of"].as_array().unwrap() {
            let wanted = ShuffleSource::of_key(pair[0].as_str());
            assert_eq!(source_name(wanted, &names, &lists(&data)).as_deref(), pair[1].as_str(), "{pair}");
        }
    }

    /// The two settings read as the phone reads them, and written as it writes them.
    #[test]
    fn reads_its_settings_as_the_phone_does() {
        let data = data();
        for pair in data["keys"].as_array().unwrap() {
            assert_eq!(ShuffleSource::of_key(pair[0].as_str()).key(), pair[1].as_str().unwrap(), "{pair}");
        }
        for pair in data["labels"].as_array().unwrap() {
            let read = ShuffleLabel::of_setting(pair[0].as_str());
            let phone: Value = pair[1].clone();
            assert_eq!(serde_json::from_str::<Value>(&read.setting()).unwrap(), phone, "{pair}");
            assert_eq!(ShuffleLabel::of_setting(Some(&read.setting())), read);
        }
    }

    /// What the button says, and says it does, in each of the app's ten languages.
    #[test]
    fn says_what_the_phone_says() {
        let data = data();
        let languages = data["words"].as_object().unwrap();
        assert_eq!(languages.len(), crate::words::languages().len());
        for (place, language) in crate::words::languages().iter().enumerate() {
            let words = crate::words::part_in::<LibraryWords>(place, "library");
            for case in languages[&language.id].as_array().unwrap() {
                let wanted = ShuffleSource::of_key(case["wanted"].as_str());
                let label = ShuffleLabel::of_setting(Some(&case["label"].to_string()));
                let (shown, spoken) = shuffle_words_for(&words, wanted, &label, "Road");
                assert_eq!(shown.as_deref(), case["said"]["shown"].as_str(), "{} {case}", language.id);
                assert_eq!(spoken, case["said"]["spoken"].as_str().unwrap(), "{} {case}", language.id);
            }
        }
        // The names of everything and of the lists made from the listening are the phone's.
        let english = Names::in_language(0);
        let phone = names(&data);
        assert_eq!(english.all, phone.all);
        assert_eq!(english.auto, phone.auto);
    }
}

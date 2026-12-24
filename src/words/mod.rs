//! Everything the desktop says, in the language chosen, as the phone says it (its src/lib/i18n:
//! `useT()`, `strings()`, `chooseLanguage`). The words are the phone's own tables, written for
//! each of its ten languages by scripts/export-phone.mjs into data/words/<id>.json, each area of
//! the app a part of them under its own name (`settings`, `menus`, `stats`…); what the desktop
//! says that the phone has no line for is in data/words/desktop.json, in the same ten languages.
//! A part is read in the language in use with English under it, so a line a translation lacks
//! is said in English rather than not at all.
//!
//! There is one language at a time for the whole app, held here as the phone holds it outside
//! React: anything making text asks for it as it makes the text, and choosing another tells
//! whoever asked to be told (`when_changed`), each putting its words in the window again, so the
//! whole window changes at once, without a restart. Numbers, dates and counts are written by
//! the language itself (`format`, `Counted`), never by the system's locale.

pub mod counted;
pub mod format;

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use counted::Counted;

/// The phone's key for the language chosen (SETTINGS.language in src/lib/db/index.ts).
pub const LANGUAGE: &str = "ui:language";

/// The tables, each language's under its BCP-47 tag, in the phone's order (LANGUAGES in its
/// i18n/languages.ts; the test holds this list to the exported one).
const TABLES: [(&str, &str); 10] = [
    ("en", include_str!("../../data/words/en.json")),
    ("tr", include_str!("../../data/words/tr.json")),
    ("de", include_str!("../../data/words/de.json")),
    ("es", include_str!("../../data/words/es.json")),
    ("fr", include_str!("../../data/words/fr.json")),
    ("it", include_str!("../../data/words/it.json")),
    ("pt-BR", include_str!("../../data/words/pt-BR.json")),
    ("ru", include_str!("../../data/words/ru.json")),
    ("ja", include_str!("../../data/words/ja.json")),
    ("zh-Hans", include_str!("../../data/words/zh-Hans.json")),
];
const LANGUAGES: &str = include_str!("../../data/words/languages.json");
const DESKTOP: &str = include_str!("../../data/words/desktop.json");

/// A language the app can speak: its tag and its name written in itself, as the phone's picker
/// lists it, for somebody who cannot read the one in use to find their own.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Language {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
struct Languages {
    languages: Vec<Language>,
}

static LISTED: LazyLock<Vec<Language>> = LazyLock::new(|| {
    serde_json::from_str::<Languages>(LANGUAGES).expect("data/words/languages.json reads").languages
});

/// The app's languages, in the phone's order.
pub fn languages() -> &'static [Language] {
    &LISTED
}

/// The language in use, by its place in [languages]. English until something says otherwise.
static NOW: AtomicUsize = AtomicUsize::new(0);

#[cfg(any(test, feature = "testing"))]
thread_local! {
    /// Each test thread speaks for itself, so that one trying Russian does not make another
    /// read Russian where it expects English.
    static TESTING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The language in use (its place in [languages]).
pub fn now() -> usize {
    #[cfg(any(test, feature = "testing"))]
    return TESTING.with(std::cell::Cell::get);
    #[cfg(not(any(test, feature = "testing")))]
    NOW.load(Ordering::Relaxed)
}

fn set_now(place: usize) {
    #[cfg(any(test, feature = "testing"))]
    TESTING.with(|now| now.set(place));
    NOW.store(place, Ordering::Relaxed);
}

/// The tag of the language in use, `en`, `pt-BR`.
pub fn tag() -> &'static str {
    TABLES[now()].0
}

/// Where [id] is among the languages, if it is one of them.
pub fn place_of(id: &str) -> Option<usize> {
    TABLES.iter().position(|(tag, _)| *tag == id)
}

/// The language to start in: JUKEBOX_LANGUAGE=<tag> for pictures, without keeping it; the one
/// chosen in Settings and kept under the phone's key; else English, the phone's DEFAULT_LANGUAGE.
/// The system's language is not followed, as the phone does not follow the phone's
/// (English by default).
pub fn start() {
    let chosen = std::env::var("JUKEBOX_LANGUAGE")
        .ok()
        .and_then(|id| place_of(&id))
        .or_else(|| crate::settings::read(LANGUAGE).and_then(|id| place_of(&id)))
        .unwrap_or(0);
    set_now(chosen);
}

thread_local! {
    /// Who puts words in the window, each asked again when the language changes.
    static TOLD: RefCell<Vec<Box<dyn Fn()>>> = RefCell::new(Vec::new());
}

/// Asks [again] whenever the language changes: whatever put words in the window puts them in
/// again. On the window's thread, where every such thing lives.
pub fn when_changed(again: impl Fn() + 'static) {
    TOLD.with(|told| told.borrow_mut().push(Box::new(again)));
}

/// Speaks [place] from now on, keeping it under the phone's key, and puts every word in the
/// window again (the phone's chooseLanguage).
pub fn choose(place: usize) {
    if place >= TABLES.len() {
        return;
    }
    crate::settings::write(LANGUAGE, TABLES[place].0);
    speak(place);
}

/// Speaks [place] from now on without keeping it, and tells everybody who asked.
pub fn speak(place: usize) {
    set_now(place.min(TABLES.len() - 1));
    // Taken out while they run, so that one of them may ask to be told of the next change.
    let told = TOLD.with(|told| std::mem::take(&mut *told.borrow_mut()));
    for again in &told {
        again();
    }
    TOLD.with(|later| {
        let mut later = later.borrow_mut();
        let added = std::mem::take(&mut *later);
        *later = told;
        later.extend(added);
    });
}

/// Words many places say alike (the phone's `common`): counts of things, and what stands in for
/// a name not known.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Common {
    pub tracks: Counted,
    pub albums: Counted,
    pub lists: Counted,
    pub files: Counted,
    pub minutes: Counted,
    pub hours: Counted,
    pub unknown_artist: String,
    /// What a row pulled sideways uncovers (SwipeRow): the queue's row taken out, a song put
    /// next or at the end of the queue.
    pub remove: String,
    pub swipe_play_next: String,
    pub swipe_queue: String,
}

/// The common words in the language in use.
pub fn common() -> Arc<Common> {
    part("common")
}

/// The Library tab's words (the words' `library`): its views, its search box over each, its
/// orders said, the kinds of page it opens, a length.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryWords {
    pub views: HashMap<String, String>,
    pub search_short: HashMap<String, String>,
    pub sorted_by: HashMap<String, String>,
    pub group_sorted_by: HashMap<String, String>,
    pub kinds: HashMap<String, String>,
    /// The button beside the order: `View`, how each view can be drawn (`list`, `tree`…), and
    /// what pressing it does.
    pub view: String,
    pub looks: HashMap<String, String>,
    pub look_switch: String,
    /// The shuffle button over the music: `Shuffle all`, and the rest of what it says.
    pub shuffle_all: String,
    pub shuffle: ShuffleWords,
    /// A folder's row in the tree: how many folders are in it.
    pub folders: Counted,
    pub shelf: ShelfWords,
    pub rack: RackWords,
    pub duration: Durations,
    /// What a record held offers (AlbumMenu).
    pub album_actions: AlbumActions,
    /// The page Find the rest of this album opens (album-rest.tsx).
    pub rest: RestWords,
    /// The heads of the song table's columns, by the column's key.
    pub columns: HashMap<String, String>,
    /// The artists' map (ArtistMap.tsx).
    pub artist_map: ArtistMapWords,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArtistMapWords {
    pub drawing: String,
    pub shuffle: String,
    pub open: String,
    pub with: String,
    pub lasso: String,
    pub lasso_hint: String,
    pub lasso_chosen: String,
    pub put_back_all: String,
    pub moved_by_hand: String,
    pub put_back: String,
    pub artists: Counted,
    pub close: String,
}

/// The rest of a record's page (library.rest): what it says while it looks, of the pressing it
/// read, of each missing track's row, and why it found nothing.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestWords {
    pub title: String,
    pub looking: String,
    pub release: Counted,
    /// The same with `{year}` after it.
    pub release_year: Counted,
    pub have: Counted,
    pub complete: String,
    pub rivals: String,
    pub unsure: String,
    pub disc: Counted,
    pub ticks: String,
    pub waiting: String,
    pub searching: String,
    pub no_match: String,
    pub search_failed: String,
    pub by_hand: String,
    pub download: Counted,
    pub nothing_ticked: String,
    pub stop: String,
    pub try_again: String,
    pub failed: RestFailed,
    pub source: RestSource,
    pub other: RestOther,
    pub on_trust: String,
    pub tube_not_found: String,
    pub looking_tube: String,
    pub reading_tube: String,
    pub ordered: Counted,
    pub undo_order: String,
}

/// Where the list was read from: `{list}` the playlist and whose, for YouTube's.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct RestSource {
    pub musicbrainz: String,
    pub youtube: String,
}

/// The quiet link to the other of the two lists.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct RestOther {
    pub youtube: String,
    pub musicbrainz: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestFailed {
    pub unnamed: String,
    pub not_found: String,
    pub offline: String,
    pub throttled: String,
    pub failed: String,
    pub gone: String,
    pub neither: String,
    pub tube: String,
}

/// The entries of a record's menu, each a label and a hint (AlbumMenu's `albumActions`).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AlbumActions {
    pub select: Said,
    pub rest: Said,
    pub look_up: Said,
    pub set_aside: Said,
    pub bring_back: Said,
}

/// A label and what it does, said under it.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Said {
    pub label: String,
    pub hint: String,
}

/// The Tracks view's shelves' words (library.shelf, Shelves.tsx): each shelf's name, `{hour}`
/// where the hour of the day goes; the heading of the songs under them; and what the buttons by
/// a shelf's name do, `{name}` the shelf's.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfWords {
    pub added: String,
    pub around: String,
    pub repeat: String,
    #[serde(rename = "while")]
    pub a_while: String,
    pub never: String,
    pub all: String,
    pub play: String,
    pub shuffle: String,
    pub queue: String,
}

/// The rack's words (library.rack): the sleeve in front opens its record (`{name}`), one beside
/// it is brought forward; and what the rack says with no records.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RackWords {
    pub open: String,
    pub open_hint: String,
    pub bring_forward: String,
    pub no_albums: String,
}

/// The shuffle button's words (library.shuffle): the heading of the menu it opens held, the whole
/// library as one of the things it plays, the way at the menu's foot to what it plays from now on,
/// its two rows under Settings › Library, the choices of what it says, the words of one's own
/// asked for; `spoken`, what it does with `{name}` where what it plays goes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShuffleWords {
    pub menu: String,
    pub everything: String,
    pub change: String,
    pub heading: String,
    pub label_heading: String,
    pub label: HashMap<String, String>,
    pub words_heading: String,
    pub words_placeholder: String,
    pub spoken: String,
}

/// A length's words (stats.duration): `45s`, `42m`, `4h`, `4h 12m`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Durations {
    pub seconds: Counted,
    pub minutes: Counted,
    pub hours: Counted,
    pub hours_minutes: Counted,
}

/// The Library tab's words in the language in use.
pub fn library() -> Arc<LibraryWords> {
    part("library")
}

/// How long, as the phone writes it (formatDuration in stats/period.ts): `45s`, `42m`, `1h 5m`.
pub fn duration(seconds: f64) -> String {
    let said = &library().duration;
    let whole = crate::text::js_round(seconds.max(0.)) as i64;
    if whole < 60 {
        return said.seconds.say(whole);
    }
    let minutes = crate::text::js_round(whole as f64 / 60.) as i64;
    if minutes < 60 {
        return said.minutes.say(minutes);
    }
    let (hours, rest) = (minutes / 60, minutes % 60);
    if rest == 0 { said.hours.say(hours) } else { said.hours_minutes.say2(hours, rest) }
}

/// The Lists tab's words (the words' `tab`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabWords {
    pub auto: HashMap<String, Named>,
    pub spoken: HashMap<String, String>,
    pub no_match: String,
    pub heard_empty: String,
    pub nothing_yet: String,
    pub list: String,
    pub lyrics_from: HashMap<String, String>,
    pub smart_detail: Counted,
    pub following_tag: Counted,
    pub everything_tagged: String,
    pub smart_hint: String,
    pub away: Counted,
    pub favorites_kept: String,
    pub smart_empty: String,
    /// What a page with nothing in it says, by what it is (`editable`, `tag`, `auto`…).
    pub empty: HashMap<String, String>,
}

/// A name and the line under it.
#[derive(Deserialize, Clone, Default)]
pub struct Named {
    pub name: String,
    pub hint: String,
}

/// The Lists tab's words in the language in use.
pub fn tab() -> Arc<TabWords> {
    part("tab")
}

/// The window's own words, the phone's (`window` in the tables), which the window's side puts in
/// its `Words` global (crates/app, words.rs).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPart {
    pub tabs: HashMap<String, String>,
    pub back: String,
    pub close: String,
    pub cancel: String,
    pub save: String,
    pub play: String,
    pub pause: String,
    pub next: String,
    pub previous: String,
    pub shuffle: String,
    pub clear_search: String,
    pub position: String,
    pub lyrics: String,
    pub up_next: Counted,
    pub parts: Counted,
    pub back_seconds: Counted,
    pub forward_seconds: Counted,
    pub jump_back: String,
    pub jump_forward: String,
    pub opens_player: String,
    pub no_lyrics: String,
    pub follow_lyrics: String,
    pub track_menu: String,
    pub view: String,
    pub pinned: String,
    pub list_menu: String,
    pub new_list: String,
    pub your_lists: String,
    pub from_listening: String,
    pub search_lists: String,
    pub follows_tag: String,
    pub smart_list: String,
    pub shuffle_list: String,
}

/// The player's buttons as the window names them, for the tray's menu (src/tray).
pub struct Buttons {
    pub play: String,
    pub pause: String,
    pub next: String,
    pub previous: String,
}

pub fn buttons() -> Buttons {
    let w = part::<WindowPart>("window");
    Buttons { play: w.play.clone(), pause: w.pause.clone(), next: w.next.clone(), previous: w.previous.clone() }
}

/// What the window says of what comes next, the player's heading over it: how many songs, or
/// for a tape how many parts, in capitals as the phone writes a heading.
pub fn up_next_heading(count: usize, tape: bool) -> String {
    format::upper(&up_next(count, tape))
}

/// The same as a tab's name rather than a heading, as it is written (the player's column).
pub fn up_next(count: usize, tape: bool) -> String {
    let w = part::<WindowPart>("window");
    let said = if tape { &w.parts } else { &w.up_next };
    said.say(count as i64)
}

/// [over] laid on [under]: what [over] has, and what only [under] has where it has nothing.
fn laid(under: &Value, over: &Value) -> Value {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            let mut out = under.clone();
            for (key, value) in over {
                let merged = match under.get(key) {
                    Some(beneath) => laid(beneath, value),
                    None => value.clone(),
                };
                out.insert(key.clone(), merged);
            }
            Value::Object(out)
        }
        (_, Value::Null) => under.clone(),
        _ => over.clone(),
    }
}

/// Each language's whole table, the desktop's own words beside the phone's, English under it:
/// read when the language is first spoken, a language never spoken never read.
static READ: [OnceLock<Value>; 10] = [const { OnceLock::new() }; 10];

/// The desktop's own words in the language at [place].
fn own_in(place: usize) -> Value {
    static DESKTOP_READ: LazyLock<HashMap<String, HashMap<String, Value>>> =
        LazyLock::new(|| serde_json::from_str(DESKTOP).expect("data/words/desktop.json reads"));
    let id = TABLES[place].0;
    Value::Object(DESKTOP_READ.iter().filter_map(|(key, by)| by.get(id).map(|word| (key.clone(), word.clone()))).collect())
}

/// The table of the language at [place], read once.
fn table(place: usize) -> &'static Value {
    READ[place].get_or_init(|| {
        let (id, text) = TABLES[place];
        let mut own: Value = serde_json::from_str(text).unwrap_or_else(|error| panic!("data/words/{id}.json reads: {error}"));
        own["desktop"] = own_in(place);
        // A phone's line that speaks of the phone is said as the desktop says it: the desktop's
        // own words named by the line's place (`discover.status.noLibrary`) are laid over it.
        let over: Vec<(String, Value)> = own["desktop"]
            .as_object()
            .map(|words| words.iter().filter(|(key, _)| key.contains('.')).map(|(key, word)| (key.clone(), word.clone())).collect())
            .unwrap_or_default();
        for (place, word) in over {
            let mut at = &mut own;
            let parts: Vec<&str> = place.split('.').collect();
            for part in &parts[..parts.len() - 1] {
                at = &mut at[*part];
            }
            at[parts[parts.len() - 1]] = word;
        }
        if place == 0 { own } else { laid(table(0), &own) }
    })
}

/// The parts already read, by language, name and what they were read as.
type Parts = HashMap<(usize, &'static str, std::any::TypeId), Arc<dyn Any + Send + Sync>>;
static PARTS: LazyLock<Mutex<Parts>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The part of the words called [name] (`menus`, `stats`), in the language in use.
pub fn part<T: DeserializeOwned + Send + Sync + 'static>(name: &'static str) -> Arc<T> {
    part_in(now(), name)
}

/// The part of the words called [name] in the language at [place].
pub fn part_in<T: DeserializeOwned + Send + Sync + 'static>(place: usize, name: &'static str) -> Arc<T> {
    let key = (place, name, std::any::TypeId::of::<T>());
    if let Some(read) = PARTS.lock().unwrap().get(&key) {
        return read.clone().downcast::<T>().expect("a part read as what it is asked as");
    }
    let value = table(place).get(name).cloned().unwrap_or(Value::Null);
    let read: Arc<T> = Arc::new(
        serde_json::from_value(value).unwrap_or_else(|error| panic!("the words' {name} part reads: {error}")),
    );
    PARTS.lock().unwrap().insert(key, read.clone());
    read
}

/// One of the desktop's own words (data/words/desktop.json), in the language in use.
pub fn own(key: &str) -> String {
    table(now())["desktop"][key].as_str().map_or_else(|| key.to_string(), str::to_string)
}

/// [said] with each `{slot}` filled: the phone's line made from a name or a time.
pub fn put(said: &str, with: &[(&str, &str)]) -> String {
    with.iter().fold(said.to_string(), |out, (slot, value)| out.replace(&format!("{{{slot}}}"), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Discover's words, as the desktop says them, speak of no phone: the lines that did are the
    /// desktop's own (desktop.json, by their place), all but the one for a phone's old build.
    #[test]
    fn discovers_words_do_not_speak_of_a_phone() {
        for place in 0..TABLES.len() {
            fn walk(at: &Value, path: String, found: &mut Vec<String>) {
                match at {
                    Value::Object(map) => map.iter().for_each(|(key, inner)| walk(inner, format!("{path}.{key}"), found)),
                    Value::String(word) if ["phone", "Android", "telefon", "Telefon", "téléphone", "teléfono", "telefono", "celular", "телефон", "端末", "手机"].iter().any(|w| word.contains(w)) => found.push(path),
                    _ => {}
                }
            }
            let mut found = Vec::new();
            walk(&table(place)["discover"], "discover".into(), &mut found);
            found.retain(|path| !path.ends_with("needsBuild"));
            assert!(found.is_empty(), "{}: {found:?}", TABLES[place].0);
        }
    }

    #[test]
    fn speaks_the_phones_languages_in_its_order() {
        let ids: Vec<&str> = languages().iter().map(|l| l.id.as_str()).collect();
        let ours: Vec<&str> = TABLES.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ours);
        assert_eq!(languages()[1].name, "Türkçe");
        assert_eq!(languages()[8].name, "日本語");
    }

    #[test]
    fn every_language_has_every_part_english_has() {
        // A part missing from a language is read in English (laid), so this holds the
        // exported tables to being whole, not the reading to being safe.
        let english: Value = serde_json::from_str(TABLES[0].1).unwrap();
        fn missing(under: &Value, over: &Value, at: String, out: &mut Vec<String>) {
            // A counted line is asked at what counts tell its wordings apart, which a language
            // may answer at fewer of (its figure written once where English writes it twice).
            let counted = |map: &serde_json::Map<String, Value>| map.keys().all(|k| k.split(' ').all(|n| n.parse::<i64>().is_ok()));
            if let (Value::Object(under), Value::Object(over)) = (under, over) {
                if counted(under) {
                    return;
                }
                for (key, value) in under {
                    match over.get(key) {
                        Some(there) => missing(value, there, format!("{at}.{key}"), out),
                        None => out.push(format!("{at}.{key}")),
                    }
                }
            }
        }
        for (id, text) in &TABLES[1..] {
            let table: Value = serde_json::from_str(text).unwrap();
            let mut out = Vec::new();
            missing(&english, &table, String::new(), &mut out);
            assert!(out.is_empty(), "{id} lacks {out:?}");
        }
    }

    #[test]
    fn the_desktops_own_words_are_in_every_language() {
        let desktop: HashMap<String, HashMap<String, String>> = serde_json::from_str(DESKTOP).unwrap();
        for (key, by) in &desktop {
            for (id, _) in &TABLES {
                assert!(by.get(*id).is_some_and(|w| !w.trim().is_empty()), "the desktop's {key} has no {id}");
            }
            assert_eq!(by.len(), TABLES.len(), "the desktop's {key} is in a language the app does not speak");
        }
    }

    /// French's own spaces in the desktop's own words, as the phone's French has them: a
    /// no-break space before a colon, a narrow one before ; ! ? (fr/index.ts).
    #[test]
    fn the_desktops_french_is_spaced_as_the_phones() {
        let desktop: HashMap<String, HashMap<String, String>> = serde_json::from_str(DESKTOP).unwrap();
        for (key, by) in &desktop {
            let french = &by["fr"];
            for (at, mark) in french.char_indices().filter(|(_, c)| [':', ';', '!', '?'].contains(c)) {
                let before = french[..at].chars().last();
                let wanted = if mark == ':' { '\u{A0}' } else { '\u{202F}' };
                assert_eq!(before, Some(wanted), "the desktop's French {key}: {mark} wants U+{:04X} before it", wanted as u32);
            }
        }
    }

    #[test]
    fn a_missing_line_is_said_in_english() {
        let english = serde_json::json!({ "a": { "b": "one", "c": "two" }, "d": ["x"] });
        let other = serde_json::json!({ "a": { "b": "bir" } });
        assert_eq!(laid(&english, &other), serde_json::json!({ "a": { "b": "bir", "c": "two" }, "d": ["x"] }));
    }
}

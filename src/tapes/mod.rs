//! The tapes, the phone's way (src/lib/tapes): the long things listened to a stretch at a time,
//! a book, an episode of a show, a recording of an evening, kept apart from the music and played
//! on from where they were left.
//!
//! Here the library's Tapes view (groups.ts, order.ts, sort.ts and the view in LibraryScreen.tsx):
//! a followed show one row for its episodes, a folder of several tapes one row, a book where its
//! files are numbered parts, a tape on its own itself; the shows, the books and the other tapes
//! apart, or by when they were last listened to all together. Where each was left is places.rs,
//! kept as it plays by keeper.rs; its speed speed.rs; the shows followed shows.rs.

pub mod bookcase;
pub mod captions;
pub mod keeper;
pub mod marks;
pub mod places;
pub mod shelves;
pub mod shows;
pub mod speed;
pub mod sponsors;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::folders::folder_key;
use crate::library::{TAPE_FOLDERS, Track};
use crate::order::added_of;
use places::{TapePlace, fresh};
use shows::Show;

/// The orders the tapes can be in (TapeSort): the ones being listened to first, by name, or by
/// what came newest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapeSort {
    Played,
    Name,
    Added,
}

impl TapeSort {
    pub const ALL: [TapeSort; 3] = [TapeSort::Played, TapeSort::Name, TapeSort::Added];

    pub fn next(self) -> TapeSort {
        let at = Self::ALL.iter().position(|&o| o == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// As the phone's setting writes it (library:sort:tapes).
    pub fn word(self) -> &'static str {
        match self {
            TapeSort::Played => "played",
            TapeSort::Name => "name",
            TapeSort::Added => "added",
        }
    }

    pub fn from_word(word: &str) -> TapeSort {
        Self::ALL.into_iter().find(|o| o.word() == word).unwrap_or(TapeSort::Played)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A followed show's episodes.
    Show,
    /// A folder whose files are numbered parts.
    Book,
    /// A folder of several, one channel's videos.
    Folder,
    /// A tape on its own.
    Single,
}

/// One tape as the library lists it (TapeGroup), its parts in their order.
#[derive(Debug, Clone)]
pub struct TapeGroup {
    pub kind: Kind,
    pub name: String,
    pub by: Option<String>,
    pub parts: Vec<Track>,
    /// A show's feed, which it is known by.
    pub feed: Option<String>,
    /// A book's or a folder's folder as it is written, which its page is opened by.
    pub folder: Option<String>,
}

/// A book's parts are numbered at the head of their file names: `01 - Elegy`.
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,4} - ").expect("a numbered part"));

/// The tapes grouped as the Tapes view shows them (tapeGroupsOf): a track of a followed show
/// under that show ([show_of] says which), a folder of two or more under its folder's name, a
/// book where its files are numbered, anything else a tape of its own; not the Tapes folder
/// itself, whose loose tapes are nothing's parts.
pub fn tape_groups_of(tapes: &[Track], show_of: impl Fn(&Track) -> Option<Show>) -> Vec<TapeGroup> {
    let mut shows: Vec<(Show, Vec<Track>)> = Vec::new();
    let mut loose: Vec<&Track> = Vec::new();
    for track in tapes {
        match show_of(track) {
            Some(show) => match shows.iter_mut().find(|(s, _)| s.feed_url == show.feed_url) {
                Some((_, parts)) => parts.push(track.clone()),
                None => shows.push((show, vec![track.clone()])),
            },
            None => loose.push(track),
        }
    }
    let mut counts: HashMap<String, Vec<&Track>> = HashMap::new();
    for track in &loose {
        counts.entry(folder_key(&track.folder).to_lowercase()).or_default().push(track);
    }
    let mut groups: Vec<TapeGroup> = shows
        .into_iter()
        .map(|(show, parts)| TapeGroup {
            kind: Kind::Show,
            name: show.title,
            by: show.author,
            parts: in_series_order(parts),
            feed: Some(show.feed_url),
            folder: None,
        })
        .collect();
    let mut placed = std::collections::HashSet::new();
    for track in loose {
        let folder = folder_key(&track.folder);
        let key = folder.to_lowercase();
        let together = counts.get(&key).map_or(&[][..], |v| &v[..]);
        let name = folder.rsplit('/').next().unwrap_or("");
        if together.len() < 2 || name.is_empty() || TAPE_FOLDERS.contains(&name.to_lowercase().as_str()) {
            groups.push(TapeGroup {
                kind: Kind::Single,
                name: track.title.clone(),
                by: track.artist.clone(),
                parts: vec![track.clone()],
                feed: None,
                folder: None,
            });
            continue;
        }
        if !placed.insert(key.clone()) {
            continue;
        }
        let parts = in_series_order(together.iter().map(|&t| t.clone()).collect());
        let numbered = parts.iter().any(|part| NUMBERED.is_match(&part.filename));
        groups.push(TapeGroup {
            kind: if numbered { Kind::Book } else { Kind::Folder },
            name: name.to_string(),
            by: parts.first().and_then(|p| p.artist.clone()),
            parts,
            feed: None,
            folder: Some(folder.to_string()),
        });
    }
    groups
}

/// The tapes in the order the library shows them (orderTapes): the ones part way through
/// first, the one last listened to at the top; then the ones not begun, in the order they came;
/// and the ones heard to the end last, latest first.
pub fn order_tapes(tapes: &[Track], places: &HashMap<String, TapePlace>) -> Vec<Track> {
    let (mut begun, mut new, mut heard) = (Vec::new(), Vec::new(), Vec::new());
    for tape in tapes {
        match places.get(&tape.id) {
            place if fresh(place) => new.push(tape.clone()),
            Some(place) if place.finished => heard.push(tape.clone()),
            _ => begun.push(tape.clone()),
        }
    }
    let at = |tape: &Track| places.get(&tape.id).map_or(0, |p| p.at);
    begun.sort_by_key(|tape| std::cmp::Reverse(at(tape)));
    heard.sort_by_key(|tape| std::cmp::Reverse(at(tape)));
    begun.into_iter().chain(new).chain(heard).collect()
}

/// What a series is carried on with at one press (nextToPlay): the one part way through that
/// was listened to last; or, with none begun, the newest of those not heard, or for a book
/// ([first]) the first of them; or nothing, where every one has been heard. [tapes] in the
/// order they go, oldest or first part first.
pub fn next_to_play<'a>(tapes: &'a [Track], places: &HashMap<String, TapePlace>, first: bool) -> Option<&'a Track> {
    let mut begun = None;
    let mut latest = i64::MIN;
    for tape in tapes {
        if let Some(place) = places.get(&tape.id)
            && !place.finished
            && place.position_sec() >= 10.
            && place.at > latest
        {
            begun = Some(tape);
            latest = place.at;
        }
    }
    if begun.is_some() {
        return begun;
    }
    let unheard = |tape: &&Track| fresh(places.get(&tape.id));
    if first { tapes.iter().find(unheard) } else { tapes.iter().rev().find(unheard) }
}

/// Tapes in the order they came out or were numbered: by the name each was filed under, its
/// numbers as numbers (inSeriesOrder).
pub fn in_series_order(mut tapes: Vec<Track>) -> Vec<Track> {
    tapes.sort_by(|a, b| natural_compare(&a.filename, &b.filename, false));
    tapes
}

/// What a tape is played with (partsOf): the other tapes of its record, by disc, number and
/// name; or the tape alone, where it has no record.
pub fn parts_of(tape: &Track, tapes: &[Track]) -> (Vec<Track>, usize) {
    if tape.album.is_none() {
        return (vec![tape.clone()], 0);
    }
    let mut parts: Vec<Track> = tapes
        .iter()
        .filter(|other| other.album == tape.album && other.artist.as_deref().unwrap_or("") == tape.artist.as_deref().unwrap_or(""))
        .cloned()
        .collect();
    parts.sort_by(|a, b| a.track.unwrap_or(0).cmp(&b.track.unwrap_or(0)).then_with(|| natural_compare(&a.filename, &b.filename, false)));
    match parts.iter().position(|part| part.id == tape.id) {
        Some(at) => (parts, at),
        None => (vec![tape.clone()], 0),
    }
}

/// What a tape is played with wherever it is played from (tapeQueueOf): an episode of a
/// followed show with the rest of the show, in the order they came out; any other tape with
/// the other parts of its record.
pub fn tape_queue_of(tape: &Track, tapes: &[Track], is_episode: bool) -> (Vec<Track>, usize) {
    if is_episode {
        let folder = folder_key(&tape.folder).to_lowercase();
        let episodes = in_series_order(tapes.iter().filter(|one| folder_key(&one.folder).to_lowercase() == folder).cloned().collect());
        if let Some(at) = episodes.iter().position(|one| one.id == tape.id) {
            return (episodes, at);
        }
    }
    parts_of(tape, tapes)
}

/// A row of the Tapes view.
#[derive(Debug, Clone)]
pub enum TapeRow {
    /// Over a part of the view, where there is more than one: the shows, the books, the rest.
    Heading(Part),
    /// A followed show, with its episodes here in the order they came out.
    Show(Show, Vec<Track>),
    /// A book or a folder of tapes, opened to its page.
    Group(TapeGroup),
    /// A tape on its own, played with its record.
    Tape(Track),
}

/// The parts of the view, which its headings name (seriesHeading, booksHeading, singlesHeading).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Following = 0,
    Books,
    Tapes,
}

/// Which of the view's parts are shown (TapeFilter): all of them, or the followed shows, the
/// books or the other tapes alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapeFilter {
    All,
    Series,
    Books,
    Tapes,
}

impl TapeFilter {
    /// In the order the tray offers them.
    pub const ALL: [TapeFilter; 4] = [TapeFilter::All, TapeFilter::Series, TapeFilter::Books, TapeFilter::Tapes];

    /// As the phone's setting writes it (library:tapes:filter).
    pub fn word(self) -> &'static str {
        match self {
            TapeFilter::All => "all",
            TapeFilter::Series => "series",
            TapeFilter::Books => "books",
            TapeFilter::Tapes => "tapes",
        }
    }

    /// The part a stored setting means; all of them for anything else (asTapeFilter).
    pub fn from_word(word: Option<&str>) -> TapeFilter {
        Self::ALL.into_iter().find(|f| Some(f.word()) == word).unwrap_or(TapeFilter::All)
    }

    fn part(self) -> Option<Part> {
        match self {
            TapeFilter::All => None,
            TapeFilter::Series => Some(Part::Following),
            TapeFilter::Books => Some(Part::Books),
            TapeFilter::Tapes => Some(Part::Tapes),
        }
    }
}

/// The Tapes view as laid out: its rows, how many each part holds as the search leaves them
/// (shows, books, other tapes), and the part shown, which is all of them where the one chosen
/// has nothing in it.
#[derive(Debug, Clone)]
pub struct TapeView {
    pub rows: Vec<TapeRow>,
    /// The parts shown, each in its own order whatever the view's: the shelves of the bookcase
    /// (LibraryScreen's `shelves`, made of `parts`).
    pub parts: Vec<(Part, Vec<TapeRow>)>,
    pub counts: [usize; 3],
    pub shown: TapeFilter,
}

impl TapeView {
    /// The filters the tray offers, each with how many it holds: all of them first, then the
    /// parts with something in them; none where only one part has, which leaves nothing to choose.
    pub fn filters(&self) -> Vec<(TapeFilter, usize)> {
        let parts: Vec<(TapeFilter, usize)> =
            TapeFilter::ALL[1..].iter().zip(self.counts).filter(|(_, count)| *count > 0).map(|(filter, count)| (*filter, count)).collect();
        if parts.len() < 2 {
            return Vec::new();
        }
        let all = parts.iter().map(|(_, count)| count).sum();
        std::iter::once((TapeFilter::All, all)).chain(parts).collect()
    }
}

/// The rows of the Tapes view with every part shown (tape_view).
pub fn tape_rows(groups: &[TapeGroup], shows: &[Show], places: &HashMap<String, TapePlace>, order: TapeSort) -> Vec<TapeRow> {
    tape_view(groups, shows, places, order, TapeFilter::All).rows
}

/// The Tapes view (LibraryScreen's tapeView): the followed shows [shows], the books, then the
/// other tapes, each in [order], under headings where more than one is shown; by when they were
/// last listened to with all of them shown, all together and without headings; [filter] the
/// part chosen, while it has something in it. [groups] are made from the tapes as order_tapes
/// left them.
pub fn tape_view(groups: &[TapeGroup], shows: &[Show], places: &HashMap<String, TapePlace>, order: TapeSort, filter: TapeFilter) -> TapeView {
    // When any of a unit's tapes was last listened to.
    let heard = |tracks: &[Track]| tracks.iter().map(|t| places.get(&t.id).map_or(0, |p| p.at)).max().unwrap_or(0);
    let added = |tracks: &[Track]| tracks.iter().filter_map(added_of).max().unwrap_or(0);
    struct Unit {
        title: String,
        added: i64,
        heard: i64,
        row: TapeRow,
    }
    let mut books = Vec::new();
    let mut loose = Vec::new();
    let mut episodes: HashMap<&str, &[Track]> = HashMap::new();
    for group in groups {
        if group.kind == Kind::Show {
            if let Some(feed) = &group.feed {
                episodes.insert(feed, &group.parts);
            }
            continue;
        }
        if group.kind == Kind::Single || group.folder.is_none() {
            if let Some(first) = group.parts.first() {
                let unit = Unit { title: first.title.clone(), added: added(&group.parts), heard: heard(&group.parts), row: TapeRow::Tape(first.clone()) };
                loose.push(unit);
            }
            continue;
        }
        let unit = Unit { title: group.name.clone(), added: added(&group.parts), heard: heard(&group.parts), row: TapeRow::Group(group.clone()) };
        if group.kind == Kind::Book { books.push(unit) } else { loose.push(unit) }
    }
    let shown: Vec<Unit> = shows
        .iter()
        .map(|show| {
            let parts = episodes.get(show.feed_url.as_str()).map_or_else(Vec::new, |parts| parts.to_vec());
            Unit { title: show.title.clone(), added: show.subscribed_at, heard: heard(&parts), row: TapeRow::Show(show.clone(), parts) }
        })
        .collect();
    let ordered = |mut units: Vec<Unit>| -> Vec<Unit> {
        match order {
            TapeSort::Name => units.sort_by(|a, b| natural_compare(&a.title, &b.title, true)),
            TapeSort::Added => units.sort_by(|a, b| b.added.cmp(&a.added)),
            TapeSort::Played => {}
        }
        units
    };
    // Shows have no order of their own to begin with: the one listened to last first, then by name.
    let shown = if order == TapeSort::Played {
        let mut shown = shown;
        shown.sort_by(|a, b| b.heard.cmp(&a.heard).then_with(|| natural_compare(&a.title, &b.title, true)));
        shown
    } else {
        ordered(shown)
    };
    let counts = [shown.len(), books.len(), loose.len()];
    // The part chosen, while it has anything in it; all of them otherwise, so that a filter
    // never leaves the view empty.
    let chosen = filter.part().map_or(0, |part| counts[part as usize]);
    let filter = if chosen > 0 { filter } else { TapeFilter::All };
    let parts: Vec<(Part, Vec<Unit>)> = [(Part::Following, shown), (Part::Books, ordered(books)), (Part::Tapes, ordered(loose))]
        .into_iter()
        .filter(|(part, units)| !units.is_empty() && filter.part().is_none_or(|one| one == *part))
        .collect();
    let shelved: Vec<(Part, Vec<TapeRow>)> = parts.iter().map(|(part, units)| (*part, units.iter().map(|u| u.row.clone()).collect())).collect();
    if order == TapeSort::Played && filter == TapeFilter::All && parts.len() > 1 {
        let mut together: Vec<(usize, Unit)> = parts.into_iter().flat_map(|(_, units)| units).enumerate().collect();
        together.sort_by(|(la, l), (ra, r)| r.heard.cmp(&l.heard).then(la.cmp(ra)));
        return TapeView { rows: together.into_iter().map(|(_, unit)| unit.row).collect(), parts: shelved, counts, shown: filter };
    }
    let headed = parts.len() > 1;
    let rows = parts
        .into_iter()
        .flat_map(|(part, units)| headed.then_some(TapeRow::Heading(part)).into_iter().chain(units.into_iter().map(|u| u.row)))
        .collect();
    TapeView { rows, parts: shelved, counts, shown: filter }
}

/// The words of the tapes' rows, the phone's own (library.tapes and the rest: the words'
/// `tapes`), in the language in use.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub following: String,
    pub books: String,
    pub tapes: String,
    pub played: String,
    left: crate::words::Counted,
    heard: crate::words::Counted,
    book_line: crate::words::Counted,
    series_line: crate::words::Counted,
    series_none: String,
    #[serde(rename = "continue")]
    pub carry_on: String,
    pub start: String,
    speed: String,
    pub show: String,
    pub book: String,
    /// The tray over the view (filter): all, series, books, tapes.
    pub filter: HashMap<String, String>,
    /// The button on the view that opens the tapes' settings.
    pub settings_button: String,
    pub page: PageSaid,
    pub marks: MarksSaid,
    pub podcasts: PodcastsSaid,
}

/// The words of the podcasts followed (PodcastsPane.tsx, podcast.tsx, the bookcase's note and
/// TapeSettings' heard episodes), the phone's own; where the phone's says "phone", the desktop's
/// own in desktop.json (`podcastHere`, `podcastsKeepHeard`, `podcastsIntro`, `podcastsPlaceholder`).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PodcastsSaid {
    pub add: String,
    pub search_failed: String,
    pub feed_failed: String,
    pub podcasts_heading: String,
    pub nothing_found: String,
    pub yours: String,
    pub none_yet: String,
    pub without_following: String,
    pub show_title: String,
    pub follow: String,
    pub unfollow: String,
    pub auto_download: String,
    auto_download_note: crate::words::Counted,
    pub fetch_next: String,
    fetch_next_note: crate::words::Counted,
    episodes: crate::words::Counted,
    pub no_episodes: String,
    pub download: String,
    download_named: String,
    pub when: HashMap<String, String>,
    pub newest: String,
    pub oldest: String,
    pub none_then: String,
    line: String,
    shelf_fresh: crate::words::Counted,
    pub delete_played: DeletePlayedSaid,
    pub section: String,
}

#[derive(serde::Deserialize)]
pub struct DeletePlayedSaid {
    pub title: String,
    after: crate::words::Counted,
}

impl DeletePlayedSaid {
    pub fn after(&self, days: i64) -> String {
        self.after.say(days)
    }
}

impl PodcastsSaid {
    pub fn auto_download_note(&self, keep: i64) -> String {
        self.auto_download_note.say(keep)
    }

    pub fn fetch_next_note(&self, count: i64) -> String {
        self.fetch_next_note.say(count)
    }

    /// Over the episodes: `Episodes · 12`.
    pub fn episodes(&self, count: usize) -> String {
        self.episodes.say(count as i64)
    }

    /// An episode's download read aloud with its name.
    pub fn download_named(&self, title: &str) -> String {
        crate::words::put(&self.download_named, &[("title", title)])
    }

    /// Under an episode's name: when it came out and how long it is, either alone where the
    /// other is not known (line: `[date, length].filter(Boolean)`).
    pub fn line(&self, date: &str, length: &str) -> String {
        match (date.is_empty(), length.is_empty()) {
            (true, _) => length.to_string(),
            (_, true) => date.to_string(),
            _ => crate::words::put(&self.line, &[("date", date), ("length", length)]),
        }
    }

    /// The note stuck to a show's case: how many of its episodes are not begun.
    pub fn shelf_fresh(&self, fresh: usize) -> String {
        self.shelf_fresh.say(fresh as i64)
    }
}

/// A switch's name and what it does.
#[derive(serde::Deserialize, Clone)]
pub struct Titled {
    pub title: String,
    pub note: String,
}

/// The words of the tapes' settings (settings.tapes, TapeSettings.tsx).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSaid {
    pub smart_rewind: Titled,
    pub voice_clarity: Titled,
    pub skip_sponsors: Titled,
    pub back: String,
    pub forward: String,
    pub jump_note: String,
    pub experimental: String,
}

/// The words of the marks (player.marks: the player's buttons and card, the page of them).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarksSaid {
    pub screen: String,
    pub heading: String,
    pub add: String,
    list: crate::words::Counted,
    note_at: String,
    pub note_hint: String,
    pub note_placeholder: String,
    pub save: String,
    pub none: String,
    pub none_anywhere: String,
    pub no_note: String,
    remove: String,
    pub edit_note: String,
    pub how_to: String,
    pub all: String,
    count: crate::words::Counted,
}

impl MarksSaid {
    /// The player's button that opens the tape's marks, with how many there are.
    pub fn list(&self, count: usize) -> String {
        self.list.say(count as i64)
    }

    /// Over the note asked for, where the mark is: `Mark at 12:34`.
    pub fn note_at(&self, time: &str) -> String {
        crate::words::put(&self.note_at, &[("time", time)])
    }

    /// A mark's cross read aloud.
    pub fn remove(&self, time: &str) -> String {
        crate::words::put(&self.remove, &[("time", time)])
    }

    /// Under a tape on the page of marks: how many it has.
    pub fn count(&self, count: usize) -> String {
        self.count.say(count as i64)
    }
}

/// The tapes' words in the language in use.
pub fn said() -> std::sync::Arc<Said> {
    crate::words::part("tapes")
}

impl Said {
    /// How many episodes a show has, nothing said of the new ones (a case's line on the
    /// bookcase: seriesLine(count, 0)).
    pub fn series_count(&self, count: usize) -> String {
        self.series_line.say2(count as i64, 0)
    }

    /// Under a show's name on its page: how many episodes, and how many of them are here (the
    /// phone's stats, "on the phone" said as this computer).
    pub fn episodes_here(&self, total: usize, here: usize) -> String {
        let count = self.series_line.say2(total as i64, 0);
        let here = crate::words::put(&crate::words::own("podcastHere"), &[("n", &crate::words::format::number(here as f64))]);
        format!("{count} · {here}")
    }

    /// The speed button read aloud, [speed] as it is shown (`1.2×`).
    pub fn speed(&self, speed: &str) -> String {
        crate::words::put(&self.speed, &[("speed", speed)])
    }
}

/// What a group's row says under its name: how many parts and how many not begun (bookLine),
/// or a show's episodes and how many are new (seriesLine, seriesNone).
pub fn group_line(parts: &[Track], places: &HashMap<String, TapePlace>, show: bool) -> String {
    let count = parts.len() as i64;
    let new = parts.iter().filter(|part| fresh(places.get(&part.id))).count() as i64;
    let said = said();
    match (show, count) {
        (true, 0) => said.series_none.clone(),
        (true, _) => said.series_line.say2(count, new),
        (false, _) => said.book_line.say2(count, new),
    }
}

/// What a tape's row says in place of its length, and how far in it is for under its cover
/// (TrackRow): `Played` once heard, how many minutes of how many part way through, its length
/// otherwise; none for a tape with no place.
pub fn row_said(id: &str, duration_sec: f64) -> Option<(String, f32)> {
    let place = places::place_of(id)?;
    let progress = places::progress_of(Some(&place));
    let length = if place.finished {
        said().played.clone()
    } else if progress.is_some() {
        let heard = (place.position_sec() / 60.).floor() as i64;
        let total = ((place.duration_sec() / 60.).round() as i64).max(1);
        said().heard.say2(heard, total)
    } else {
        let seconds = duration_sec.round() as u64;
        format!("{}:{:02}", seconds / 60, seconds % 60)
    };
    Some((length, progress.unwrap_or(0.) as f32))
}

/// How long is left of a tape part way through, `12 min left` (left).
pub fn left_said(place: &TapePlace) -> String {
    let minutes = (((place.duration_sec() - place.position_sec()) / 60.).round() as i64).max(1);
    said().left.say(minutes)
}

/// One step of a name as a collator with numbers as numbers takes it (localeCompare with
/// `numeric`): a run of digits by its value, any other character by its kind (spaces, then
/// marks, then letters), and a letter by the plain letter it is built on.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Space(char),
    Mark(char),
    Number(usize, String),
    Letter(String),
}

/// [text]'s steps at the first level, where only what letter it is counts; and what tells two
/// equal there apart after: the accents, then the case (the small letter first).
fn steps(text: &str) -> (Vec<Step>, Vec<String>, Vec<bool>) {
    let mut first = Vec::new();
    let mut accents = Vec::new();
    let mut capitals = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = String::from(c);
            while let Some(&d) = chars.peek().filter(|d| d.is_ascii_digit()) {
                digits.push(d);
                chars.next();
            }
            let value = digits.trim_start_matches('0').to_string();
            first.push(Step::Number(value.len(), value));
        } else if c.is_whitespace() {
            first.push(Step::Space(c));
        } else if c.is_alphanumeric() {
            let decomposed: String = c.nfd().collect();
            let base: String = decomposed.chars().take(1).flat_map(char::to_lowercase).collect();
            first.push(Step::Letter(base));
            accents.push(decomposed.chars().skip(1).collect());
            capitals.push(c.is_uppercase());
        } else {
            first.push(Step::Mark(c));
        }
    }
    (first, accents, capitals)
}

/// Two names as the phone's `localeCompare(…, { numeric: true })` puts them: `Part 9` before
/// `Part 10`, case and accents only telling apart names otherwise the same, and with [base]
/// (`sensitivity: 'base'`) not even those.
pub fn natural_compare(left: &str, right: &str, base: bool) -> Ordering {
    let (lf, la, lc) = steps(left);
    let (rf, ra, rc) = steps(right);
    let order = lf.cmp(&rf);
    if base || order != Ordering::Equal {
        return order;
    }
    // Small letters before capitals, as the collator has them.
    la.cmp(&ra).then_with(|| lc.cmp(&rc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::phone::{data, ids, music_and_tapes, strings};

    /// The phone's own groups of tapes (data/library.json): a book of numbered parts, a folder of
    /// one channel's videos, a tape loose in the Tapes folder and one alone in its own; and what
    /// each tape is played with.
    #[test]
    fn groups_tapes_as_the_phone_does() {
        let (_, tapes) = music_and_tapes();
        let phone = data();
        let groups = tape_groups_of(&tapes, |_| None);
        let theirs = phone["tapeGroups"].as_array().unwrap();
        assert_eq!(groups.len(), theirs.len());
        for (ours, theirs) in groups.iter().zip(theirs) {
            assert_eq!(kind_word(ours.kind), theirs["kind"].as_str().unwrap(), "{}", ours.name);
            assert_eq!(ours.name, theirs["name"].as_str().unwrap());
            assert_eq!(ours.by.as_deref(), theirs["by"].as_str(), "{}", ours.name);
            assert_eq!(ids(&ours.parts), strings(&theirs["parts"]), "{}", ours.name);
            assert_eq!(ours.folder.as_deref(), theirs["folder"].as_str(), "{}", ours.name);
        }
        for parts in phone["tapeParts"].as_array().unwrap() {
            let tape = tapes.iter().find(|t| t.id == parts[0].as_str().unwrap()).unwrap();
            let (tracks, at) = parts_of(tape, &tapes);
            assert_eq!(ids(&tracks), strings(&parts[1]), "{}", tape.id);
            assert_eq!(at as u64, parts[2].as_u64().unwrap(), "{}", tape.id);
        }
    }

    /// Names in the order the phone's collator puts them, numbers as numbers (inSeriesOrder).
    #[test]
    fn puts_names_in_series_as_the_phone_does() {
        let phone = strings(&data()["series"]);
        let mut names = phone.clone();
        names.reverse();
        names.sort_by(|a, b| natural_compare(a, b, false));
        assert_eq!(names, phone);
    }

    fn kind_word(kind: Kind) -> &'static str {
        match kind {
            Kind::Show => "show",
            Kind::Book => "book",
            Kind::Folder => "folder",
            Kind::Single => "single",
        }
    }

    /// The made-up places and shows of data/tapes.json, as the desktop reads them.
    fn tapes_data() -> (serde_json::Value, HashMap<String, TapePlace>, Vec<Show>) {
        let phone: serde_json::Value = serde_json::from_str(include_str!("../../data/tapes.json")).unwrap();
        let places = phone["places"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, p)| {
                let ms = |key: &str| (p[key].as_f64().unwrap() * 1000.) as i64;
                let place = TapePlace { position_ms: ms("positionSec"), duration_ms: ms("durationSec"), at: p["at"].as_i64().unwrap(), finished: p["finished"].as_bool().unwrap() };
                (id.clone(), place)
            })
            .collect();
        let shows = phone["shows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|show| Show {
                feed_url: show["feedUrl"].as_str().unwrap().into(),
                title: show["title"].as_str().unwrap().into(),
                author: show["author"].as_str().map(String::from),
                subscribed_at: show["subscribedAt"].as_i64().unwrap(),
                image: None,
                folder: show["folder"].as_str().unwrap().into(),
            })
            .collect();
        (phone, places, shows)
    }

    /// With places and a followed show: the tapes in the phone's order (orderTapes), grouped with
    /// the show's episodes under it (tapeGroupsOf), and what each carries on with (nextToPlay).
    #[test]
    fn orders_and_groups_with_places_and_shows_as_the_phone_does() {
        let (_, tapes) = music_and_tapes();
        let (phone, places, shows) = tapes_data();
        let root = data()["root"].as_str().unwrap().to_string();
        let ordered = order_tapes(&tapes, &places);
        assert_eq!(ids(&ordered), strings(&phone["ordered"]));
        let series = shows::series_by_folder(&shows, &root);
        let groups = tape_groups_of(&ordered, |track| shows::series_of(&track.folder, &series).cloned());
        let theirs = phone["groups"].as_array().unwrap();
        assert_eq!(groups.len(), theirs.len());
        for (ours, theirs) in groups.iter().zip(theirs) {
            assert_eq!(kind_word(ours.kind), theirs["kind"].as_str().unwrap(), "{}", ours.name);
            assert_eq!(ours.name, theirs["name"].as_str().unwrap());
            assert_eq!(ours.by.as_deref(), theirs["by"].as_str(), "{}", ours.name);
            assert_eq!(ids(&ours.parts), strings(&theirs["parts"]), "{}", ours.name);
            assert_eq!(ours.feed.as_deref(), theirs["feed"].as_str(), "{}", ours.name);
            assert_eq!(ours.folder.as_deref(), theirs["folder"].as_str(), "{}", ours.name);
            let next = |first| next_to_play(&ours.parts, &places, first).map(|t| t.id.as_str());
            assert_eq!(next(false), theirs["next"].as_str(), "{}", ours.name);
            assert_eq!(next(true), theirs["first"].as_str(), "{}", ours.name);
        }
    }

    /// The view's rows as LibraryScreen lays them out (its tapeView, worked out inside the
    /// screen and so not exported): the shows, the books and the other tapes apart under
    /// headings, each part in the order chosen; by listening, all together and without
    /// headings, the one listened to last first.
    #[test]
    fn lays_the_view_out_as_the_phone_does() {
        let (_, tapes) = music_and_tapes();
        let said = |rows: Vec<TapeRow>| -> Vec<String> {
            rows.into_iter()
                .map(|row| match row {
                    TapeRow::Heading(part) => format!("# {part:?}"),
                    TapeRow::Show(show, parts) => format!("{} ({})", show.title, parts.len()),
                    TapeRow::Group(group) => group.name,
                    TapeRow::Tape(track) => track.title,
                })
                .collect()
        };
        let none = HashMap::new();
        let groups = tape_groups_of(&tapes, |_| None);
        assert_eq!(
            said(tape_rows(&groups, &[], &none, TapeSort::Name)),
            ["# Books", "The Art of War", "# Tapes", "Bir Tat Bir Doku 3 C", "Channel", "Lone Chapter", "Talk Show"]
        );
        assert_eq!(
            said(tape_rows(&groups, &[], &none, TapeSort::Added)),
            ["# Books", "The Art of War", "# Tapes", "Talk Show", "Lone Chapter", "Bir Tat Bir Doku 3 C", "Channel"]
        );
        assert_eq!(
            said(tape_rows(&groups, &[], &none, TapeSort::Played)),
            ["The Art of War", "Channel", "Bir Tat Bir Doku 3 C", "Lone Chapter", "Talk Show"]
        );
        let (_, places, shows) = tapes_data();
        let root = data()["root"].as_str().unwrap().to_string();
        let series = shows::series_by_folder(&shows, &root);
        let groups = tape_groups_of(&order_tapes(&tapes, &places), |track| shows::series_of(&track.folder, &series).cloned());
        assert_eq!(
            said(tape_rows(&groups, &shows, &places, TapeSort::Name)),
            [
                "# Following", "Quiet: A Show? (0)", "Talk Show (3)", "# Books", "The Art of War", "# Tapes", "Bir Tat Bir Doku 3 C",
                "Channel", "Lone Chapter"
            ]
        );
        assert_eq!(
            said(tape_rows(&groups, &shows, &places, TapeSort::Played)),
            ["Talk Show (3)", "Channel", "The Art of War", "Lone Chapter", "Bir Tat Bir Doku 3 C", "Quiet: A Show? (0)"]
        );
        // One part chosen: that part alone, without its heading, in the order chosen (listening
        // too); the tray offers all of them first, then each part with how many it holds.
        let view = tape_view(&groups, &shows, &places, TapeSort::Played, TapeFilter::Books);
        assert_eq!(view.shown, TapeFilter::Books);
        assert_eq!(said(view.rows), ["The Art of War"]);
        assert_eq!(view.counts, [2, 1, 3]);
        let view = tape_view(&groups, &shows, &places, TapeSort::Name, TapeFilter::Tapes);
        assert_eq!(said(view.rows.clone()), ["Bir Tat Bir Doku 3 C", "Channel", "Lone Chapter"]);
        assert_eq!(
            view.filters(),
            [(TapeFilter::All, 6), (TapeFilter::Series, 2), (TapeFilter::Books, 1), (TapeFilter::Tapes, 3)]
        );
        // A part with nothing in it chosen: all of them, so that the view is never left empty; a
        // view of one part has no tray.
        let groups = tape_groups_of(&tapes, |_| None);
        let view = tape_view(&groups, &[], &none, TapeSort::Name, TapeFilter::Series);
        assert_eq!(view.shown, TapeFilter::All);
        assert_eq!(said(view.rows.clone())[0], "# Books");
        let alone: Vec<TapeGroup> = groups.into_iter().filter(|g| g.kind == Kind::Book).collect();
        assert!(tape_view(&alone, &[], &none, TapeSort::Name, TapeFilter::All).filters().is_empty());
        assert_eq!(TapeFilter::from_word(Some("books")), TapeFilter::Books);
        assert_eq!(TapeFilter::from_word(Some("nonsense")), TapeFilter::All);
    }
}

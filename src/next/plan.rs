//! When the end of the queue is seen to, and with how many songs (Settings › What plays next ›
//! Keep playing similar songs), the phone's player/autoplay/plan.ts: told how the queue stands,
//! it answers whether songs are wanted yet; what they are is similar.rs's.

/// What was chosen for the end of the queue (AutoplayMode). New songs from Discover (`fresh`,
/// `mixed`) are the phone's to fetch; the desktop has no Discover, and the library stands in
/// for them as it does on a phone that cannot have them (freshTrouble's `unavailable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoplayMode {
    Off,
    Library,
    Fresh,
    Mixed,
}

pub const AUTOPLAY_MODES: [AutoplayMode; 4] = [AutoplayMode::Off, AutoplayMode::Library, AutoplayMode::Fresh, AutoplayMode::Mixed];

impl AutoplayMode {
    pub fn key(self) -> &'static str {
        match self {
            AutoplayMode::Off => "off",
            AutoplayMode::Library => "library",
            AutoplayMode::Fresh => "fresh",
            AutoplayMode::Mixed => "mixed",
        }
    }

    /// The setting as it was kept, anything unreadable off (modeFrom).
    pub fn from(stored: Option<&str>) -> AutoplayMode {
        AUTOPLAY_MODES.into_iter().find(|mode| Some(mode.key()) == stored).unwrap_or(AutoplayMode::Off)
    }

    /// How many songs are left after the one playing when the next ones are added (LOW_WATER):
    /// the library's are a moment's arithmetic, new songs a download.
    pub fn low_water(self) -> usize {
        match self {
            AutoplayMode::Off => 0,
            AutoplayMode::Library => 2,
            AutoplayMode::Fresh | AutoplayMode::Mixed => 3,
        }
    }
}

/// With new songs only and none in yet, how many of the library's bridge the gap once the queue is
/// down to its last song (BRIDGE).
pub const BRIDGE: u32 = 2;

/// Whether a song in the queue is one of Discover's new songs (isFreshId).
pub fn is_fresh_id(id: &str) -> bool {
    id.starts_with("discover:")
}

/// Which heading the picks go under, said of what they turned out to be rather than what was asked
/// for (sectionKind): `library`, `fresh` or `mixed`.
pub fn section_kind<'a>(ids: impl IntoIterator<Item = &'a str>) -> &'static str {
    let (mut all, mut fresh) = (0, 0);
    for id in ids {
        all += 1;
        fresh += usize::from(is_fresh_id(id));
    }
    if fresh == 0 {
        "library"
    } else if fresh == all {
        "fresh"
    } else {
        "mixed"
    }
}

/// Two of the library's, then one new song, and so on (interleave): a mixed batch keeps its
/// two-and-one, the library's songs drawn with no artist twice running.
pub fn interleave<T>(familiar: Vec<T>, fresh: Vec<T>, every: usize) -> Vec<T> {
    let mut out = Vec::with_capacity(familiar.len() + fresh.len());
    let mut familiar = familiar.into_iter().peekable();
    let mut fresh = fresh.into_iter().peekable();
    while familiar.peek().is_some() || fresh.peek().is_some() {
        let fresh_turn = out.len() % every == every - 1;
        if (fresh_turn && fresh.peek().is_some()) || familiar.peek().is_none() {
            out.extend(fresh.next());
        } else {
            out.extend(familiar.next());
        }
    }
    out
}

/// How much further ahead of that Discover is asked to get new songs ready (PREPARE_AHEAD).
pub const PREPARE_AHEAD: usize = 3;

/// How many songs a top-up adds of each kind, as chosen (BatchSizes): the library's, and new
/// songs from Discover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchSizes {
    pub library: u32,
    pub fresh: u32,
}

pub const DEFAULT_SIZES: BatchSizes = BatchSizes { library: 8, fresh: 4 };
/// What can be chosen (SIZE_RANGES).
pub const LIBRARY_RANGE: (u32, u32) = (1, 30);
pub const FRESH_RANGE: (u32, u32) = (1, 10);

/// A whole number in [range], as JavaScript's Number reads one from a stored string (wholeIn).
fn whole_in(text: Option<&str>, range: (u32, u32)) -> Option<u32> {
    let value = crate::sound::js_number(text?)?;
    (value.fract() == 0. && value >= f64::from(range.0) && value <= f64::from(range.1)).then_some(value as u32)
}

impl BatchSizes {
    /// The sizes as they were kept, `library,fresh`, each outside its range the default
    /// (sizesFrom).
    pub fn from(stored: Option<&str>) -> BatchSizes {
        let mut parts = stored.unwrap_or("").split(',');
        let library = parts.next();
        let fresh = parts.next();
        BatchSizes {
            library: whole_in(library, LIBRARY_RANGE).unwrap_or(DEFAULT_SIZES.library),
            fresh: whole_in(fresh, FRESH_RANGE).unwrap_or(DEFAULT_SIZES.fresh),
        }
    }

    /// As the setting keeps them.
    pub fn stored(self) -> String {
        format!("{},{}", self.library, self.fresh)
    }

    /// One top-up's batch for [mode] (batchFor): a mixed one three quarters of each.
    pub fn batch_for(self, mode: AutoplayMode) -> BatchSizes {
        let three_quarters = |n: u32| (crate::text::js_round(f64::from(n * 3) / 4.) as u32).max(1);
        match mode {
            AutoplayMode::Library => BatchSizes { library: self.library, fresh: 0 },
            AutoplayMode::Fresh => BatchSizes { library: 0, fresh: self.fresh },
            AutoplayMode::Mixed | AutoplayMode::Off => BatchSizes { library: three_quarters(self.library), fresh: three_quarters(self.fresh) },
        }
    }
}

/// How the queue stands, as far as its end is concerned (QueueStanding).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Standing {
    pub mode: AutoplayMode,
    pub repeat: crate::queue::Repeat,
    /// The picked songs were taken out by hand: this queue is not given more.
    pub dismissed: bool,
    pub length: usize,
    pub current: isize,
    /// The player ran off the end of the queue and stands there.
    pub ended: bool,
    /// The song after the one playing is a picked one.
    pub next_is_picked: bool,
}

/// Whether the end of the queue wants seeing to, and how (TopUp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopUp {
    None,
    /// The player stopped at an end that has picked songs after it now: on from that one.
    Resume(usize),
    /// Not yet, but Discover should be getting new songs ready.
    Prepare,
    /// Songs now; urgent is the queue down to its last song or past it.
    Add { urgent: bool },
}

/// Whether the end of the queue wants seeing to (topUp): never with repeat on, never for a queue
/// whose picks were taken out, never with nothing played to go on from.
pub fn top_up(q: Standing) -> TopUp {
    if q.mode == AutoplayMode::Off || q.repeat != crate::queue::Repeat::Off || q.dismissed {
        return TopUp::None;
    }
    if q.length == 0 || q.current < 0 || q.current as usize >= q.length {
        return TopUp::None;
    }
    let remaining = q.length - 1 - q.current as usize;
    if q.ended && remaining > 0 {
        return if q.next_is_picked { TopUp::Resume(q.current as usize + 1) } else { TopUp::None };
    }
    if q.ended {
        return TopUp::Add { urgent: true };
    }
    let low = q.mode.low_water();
    if remaining <= low {
        return TopUp::Add { urgent: remaining <= 1 };
    }
    if q.mode != AutoplayMode::Library && remaining <= low + PREPARE_AHEAD {
        return TopUp::Prepare;
    }
    TopUp::None
}

/// [items] moved about so that no artist follows themself where that can be done (apart): each
/// time the first whose artist is not the one just before; where every one left is, the next
/// of them anyway. [before] is the artist of the song they follow.
pub fn apart<T>(items: Vec<T>, artist_of: impl Fn(&T) -> String, before: Option<String>) -> Vec<T> {
    let mut waiting = items;
    let mut out = Vec::with_capacity(waiting.len());
    let mut last = before;
    while !waiting.is_empty() {
        let at = waiting
            .iter()
            .position(|item| {
                let artist = artist_of(item);
                last.as_deref().is_none_or(str::is_empty) || artist.is_empty() || Some(artist.as_str()) != last.as_deref()
            })
            .unwrap_or(0);
        let taken = waiting.remove(at);
        let artist = artist_of(&taken);
        last = (!artist.is_empty()).then_some(artist);
        out.push(taken);
    }
    out
}

#[cfg(test)]
mod tests {
    /// The heading over the picks named as the phone names it (sectionKind).
    #[test]
    fn names_the_picks_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/next.json")).unwrap();
        for case in data["autoplay"]["kinds"].as_array().unwrap() {
            let ids: Vec<&str> = case[0].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
            assert_eq!(section_kind(ids.iter().copied()), case[1].as_str().unwrap(), "{case}");
        }
    }

    use super::*;
    use crate::next::tests::data;
    use crate::queue::Repeat;

    /// Every standing the phone was asked about, and what it answered.
    #[test]
    fn sees_to_the_end_as_the_phone_does() {
        let cases = data()["autoplay"]["standings"].as_array().unwrap().clone();
        for case in cases {
            let q = &case[0];
            let standing = Standing {
                mode: AutoplayMode::from(q["mode"].as_str()),
                repeat: Repeat::from(q["repeat"].as_str()),
                dismissed: q["dismissed"] == true,
                length: q["length"].as_u64().unwrap() as usize,
                current: q["currentIndex"].as_i64().unwrap() as isize,
                ended: q["ended"] == true,
                next_is_picked: q["nextIsPicked"] == true,
            };
            // The phone's player lent to a game, which the desktop has not: nothing to see to.
            let phone = match (q["onLoan"] == true, case[1]["kind"].as_str().unwrap()) {
                (true, _) => continue,
                (_, "none") => TopUp::None,
                (_, "prepare") => TopUp::Prepare,
                (_, "resume") => TopUp::Resume(case[1]["index"].as_u64().unwrap() as usize),
                (_, "add") => TopUp::Add { urgent: case[1]["urgent"] == true },
                (_, other) => panic!("{other}"),
            };
            assert_eq!(top_up(standing), phone, "{case}");
        }
    }

    #[test]
    fn reads_and_sizes_as_the_phone_does() {
        let autoplay = &data()["autoplay"];
        for case in autoplay["modes"].as_array().unwrap() {
            assert_eq!(AutoplayMode::from(case[0].as_str()).key(), case[1].as_str().unwrap(), "{case}");
        }
        for case in autoplay["sizes"].as_array().unwrap() {
            let sizes = BatchSizes::from(case[0].as_str());
            assert_eq!((sizes.library, sizes.fresh), (case[1]["library"].as_u64().unwrap() as u32, case[1]["fresh"].as_u64().unwrap() as u32), "{case}");
        }
        for case in autoplay["batches"].as_array().unwrap() {
            let sizes = BatchSizes { library: case[1]["library"].as_u64().unwrap() as u32, fresh: case[1]["fresh"].as_u64().unwrap() as u32 };
            let batch = sizes.batch_for(AutoplayMode::from(case[0].as_str()));
            assert_eq!((batch.library, batch.fresh), (case[2]["library"].as_u64().unwrap() as u32, case[2]["fresh"].as_u64().unwrap() as u32), "{case}");
        }
        for (mode, low) in autoplay["lowWater"].as_object().unwrap() {
            assert_eq!(AutoplayMode::from(Some(mode)).low_water() as u64, low.as_u64().unwrap());
        }
    }

    #[test]
    fn keeps_artists_apart_as_the_phone_does() {
        let library = &data()["library"];
        let lead = |id: &str| {
            library["candidates"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap()["lead"].as_str().unwrap().to_string()
        };
        for case in data()["autoplay"]["apart"].as_array().unwrap() {
            let ids: Vec<String> = serde_json::from_value(case["ids"].clone()).unwrap();
            let before = case["before"].as_str().map(str::to_string);
            let out = apart(ids, |id| lead(id), before);
            let phone: Vec<String> = serde_json::from_value(case["apart"].clone()).unwrap();
            assert_eq!(out, phone, "{case}");
        }
    }
}

//! The rack's order by the colours of the covers, which it starts in (colourOrder.ts,
//! albumColours.ts): the reds through orange, yellow, green and blue to violet and pink, then the
//! covers with no colour to speak of, black to white, then those not read yet. Each record's
//! colour is the one its cover reads as on the whole (CoverColour's `main`, as the player's line
//! of the sound is drawn in: recap::cover_colour), a record with no cover its paper sleeve's
//! label's; read once and kept by the record's key where the phone keeps them
//! (library:albumColours), a sleeve's marked to be looked at again once a run, a cover having
//! perhaps come since. Read a few at a time behind the window and handed out together when all
//! are read: handed out one by one, the rack would reorder itself under the pointer.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use rayon::prelude::*;

use crate::albums::Album;

/// Where the colours are kept (SETTINGS.albumColours).
pub const COLOURS_SETTING: &str = "library:albumColours";
/// The mark on a colour read from a paper sleeve, there being no cover.
const SLEEVE: &str = "~";

/// Below this much colour, or this near black or white, a cover is counted as having none.
const GREY: f64 = 0.14;
const DARK: f64 = 0.08;
const LIGHT: f64 = 0.94;
/// Where the rainbow starts: just short of red, so that the pinks that lean towards it end the
/// run rather than splitting the reds.
const START: f64 = 345.;

/// Hue (0–360), saturation and lightness (0–1) of a `#rrggbb` colour (hslOf).
pub fn hsl_of(hex: &str) -> Option<(f64, f64, f64)> {
    let digits = hex.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    let (r, g, b) = (((n >> 16) & 255) as f64 / 255., ((n >> 8) & 255) as f64 / 255., (n & 255) as f64 / 255.);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.;
    if max == min {
        return Some((0., 0., l));
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2. - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6. } else { 0. }
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    Some((h * 60., s, l))
}

/// A number that puts a colour in its place (colourRank): the colours by hue from red round to
/// pink, in [0, 1); the colourless after them by lightness, in [1, 2).
pub fn colour_rank(hex: &str) -> Option<f64> {
    let (h, s, l) = hsl_of(hex)?;
    if s < GREY || l < DARK || l > LIGHT {
        return Some(1. + l);
    }
    Some(((h - START + 360.) % 360.) / 360. * 0.999)
}

/// [items] in the order of their colours (byColour); those [colour_of] has none for at the end,
/// in the order they came.
pub fn by_colour<T>(items: Vec<T>, colour_of: impl Fn(&T) -> Option<String>) -> Vec<T> {
    let mut ranked: Vec<(f64, usize, T)> =
        items.into_iter().enumerate().map(|(at, item)| (colour_of(&item).as_deref().and_then(colour_rank).unwrap_or(3.), at, item)).collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, item)| item).collect()
}

/// The window's `sections::colours_wanted` (crates/app): the records asked about while a reading
/// was under way, asked about again once it is done, with the window's covers.
pub static WANTED_AGAIN: crate::hook::Hook<fn(Vec<Album>)> = crate::hook::Hook::new();

thread_local! {
    /// The colours known, as kept (a sleeve's with its mark); read from the setting when first
    /// wanted.
    static KNOWN: RefCell<Option<HashMap<String, String>>> = const { RefCell::new(None) };
    /// The records looked at again this run, a sleeve's colour or none found.
    static LOOKED_AGAIN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Whether a reading is under way, and whether the records were asked about again meanwhile.
    static READING: Cell<bool> = const { Cell::new(false) };
    static AGAIN: RefCell<Option<Vec<Album>>> = const { RefCell::new(None) };
}

fn with_known<T>(work: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
    KNOWN.with(|known| {
        let mut known = known.borrow_mut();
        let map = known.get_or_insert_with(|| {
            crate::settings::read(COLOURS_SETTING)
                .and_then(|kept| serde_json::from_str::<HashMap<String, serde_json::Value>>(&kept).ok())
                .map(|kept| kept.into_iter().filter_map(|(key, hex)| hex.as_str().map(|hex| (key, hex.to_string()))).collect())
                .unwrap_or_default()
        });
        work(map)
    })
}

/// The library's covers made: the records whose small cover was not there yet are read when next
/// asked for.
pub fn covers_made() {
    let known: HashSet<String> = with_known(|known| known.keys().cloned().collect());
    LOOKED_AGAIN.with(|looked| looked.borrow_mut().retain(|key| known.contains(key)));
}

/// The colour of [key]'s cover as handed out (without a sleeve's mark), where it is known.
pub fn colour_of(key: &str) -> Option<String> {
    with_known(|known| known.get(key).map(|hex| hex.trim_start_matches(SLEEVE).to_string())).filter(|hex| !hex.is_empty())
}

/// The colours of [albums] read where they are not known yet (or are only a sleeve's, once a
/// run), behind the window; [done] told on the window's thread once all are, if any were.
pub fn read_all(albums: &[Album], covers: &crate::songs::Covers, done: fn()) {
    if READING.with(Cell::get) {
        AGAIN.with(|again| *again.borrow_mut() = Some(albums.to_vec()));
        return;
    }
    let wanted: Vec<(String, crate::library::Track)> = with_known(|known| {
        albums
            .iter()
            .filter(|album| match known.get(&album.key) {
                None => true,
                Some(hex) if hex.is_empty() || hex.starts_with(SLEEVE) => !LOOKED_AGAIN.with(|looked| looked.borrow().contains(&album.key)),
                Some(_) => false,
            })
            .filter_map(|album| covers.standing_for(&album.tracks[..album.tracks.len().min(16)]).map(|track| (album.key.clone(), track.clone())))
            .collect()
    });
    // A test's made-up records are read from no cover, whose sleeves would be made in the cache
    // of the library on the computer.
    if wanted.is_empty() || cfg!(any(test, feature = "testing")) {
        return;
    }
    LOOKED_AGAIN.with(|looked| looked.borrow_mut().extend(wanted.iter().map(|(key, _)| key.clone())));
    READING.with(|reading| reading.set(true));
    // Read from the small covers the lists draw (a hundred and twenty-eight across), which the
    // library has made already: CoverColour reads a picture brought down to about that size
    // anyway, and making the large cover of every record to read it, on a first run, took the
    // window to 500 MB and left it at 355.
    let cache = crate::places::cache_folder();
    std::thread::spawn(move || {
        // None where the small cover is not made yet (a first run): asked again once it is.
        let read: Vec<(String, Option<String>)> = crate::memory::decoding(|| {
            wanted
                .par_iter()
                .map(|(key, track)| {
                    let read = crate::covers::small_for(&cache, track).map(|path| {
                        let sleeve = crate::covers::is_sleeve(&path);
                        let reading = image::open(&path).ok().and_then(|picture| crate::recap::cover_colour::reading_of(&picture, sleeve));
                        match reading {
                            Some((stops, main)) => {
                                let hex = if main.is_empty() { stops[1].clone() } else { main };
                                if sleeve { format!("{SLEEVE}{hex}") } else { hex }
                            }
                            None => String::new(),
                        }
                    });
                    (key.clone(), read)
                })
                .collect()
        });
        crate::memory::give_back();
        let _ = slint::invoke_from_event_loop(move || {
            READING.with(|reading| reading.set(false));
            let kept = with_known(|known| {
                for (key, hex) in read {
                    match hex {
                        Some(hex) => {
                            known.insert(key, hex);
                        }
                        // Left unknown, to be read once the covers are made (covers_made).
                        None => {}
                    }
                }
                serde_json::to_string(&*known).unwrap_or_default()
            });
            crate::settings::write(COLOURS_SETTING, &kept);
            done();
            if let Some(again) = AGAIN.with(|again| again.borrow_mut().take()) {
                if let Some(wanted) = WANTED_AGAIN.get() {
                    wanted(again);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each colour's place and a run of covers in order, as the phone's colourOrder puts them.
    #[test]
    fn orders_by_colour_as_the_phone_does() {
        let phone: serde_json::Value = serde_json::from_str(include_str!("../../data/flow.json")).unwrap();
        for case in phone["colours"]["ranks"].as_array().unwrap() {
            let ours = colour_rank(case[0].as_str().unwrap());
            match case[1].as_f64() {
                Some(theirs) => assert!((ours.unwrap() - theirs).abs() < 1e-9, "{case}"),
                None => assert_eq!(ours, None, "{case}"),
            }
        }
        let given: Vec<Option<String>> =
            phone["colours"]["given"].as_array().unwrap().iter().map(|hex| hex.as_str().map(String::from)).collect();
        let ours: Vec<usize> = by_colour((0..given.len()).collect(), |at| given[*at].clone());
        let theirs: Vec<usize> = phone["colours"]["ordered"].as_array().unwrap().iter().map(|at| at.as_u64().unwrap() as usize).collect();
        assert_eq!(ours, theirs);
    }
}

//! The tapes on a bookcase, the window's side (the phone's TapeShelves.tsx and LibraryScreen's
//! `shelves`): the Tapes view's parts as shelves (the books, being read first; the shows
//! followed; the other tapes; what has been heard to the end at the end of each), laid out by
//! jukebox_logic's tapes::bookcase across the width the view has, each thing with its cover made
//! from as many pixels as it is drawn on (a spine is its cover cut to its height). What a press
//! does is sections.rs's: a show opens its page, a book or a folder its own, a tape on its own
//! plays; held, a tape on its own has its menu.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use slint::{Color, ComponentHandle, Image, ModelRc, SharedString, VecModel};

use jukebox_logic::tapes::bookcase::{self, Item, Kind as Stands, Line, SIDES, Shelf, hsl, hue_of, lines_of};
use jukebox_logic::tapes::places::TapePlace;
use jukebox_logic::tapes::shelves::{Heard, finished_last, heard_of, reading, reading_first};
use jukebox_logic::tapes::{Kind, Part, TapeRow, TapeView, next_to_play};

use crate::library::Track;
use crate::{AppWindow, Bookcase, BookcaseChip, ShelfLine, ShelfThing, TapeChip, playing};

#[derive(Default)]
struct Shown {
    /// The things of each line, by their place on it.
    lines: Vec<Vec<(TapeRow, Vec<Track>)>>,
    /// The width laid out for.
    width: f32,
    /// What was last laid out, to lay out again when the width changes.
    parts: Vec<(Part, Vec<TapeRow>)>,
    titles: [String; 3],
    /// Covers made at a size, by the song and the pixels across.
    covers: HashMap<(String, u32), Image>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

/// The parts of a row as the shelf weighs them.
fn parts_of(row: &TapeRow) -> Vec<Track> {
    match row {
        TapeRow::Show(_, parts) => parts.clone(),
        TapeRow::Group(group) => group.parts.clone(),
        TapeRow::Tape(track) => vec![track.clone()],
        TapeRow::Heading(_) => Vec::new(),
    }
}

fn kind_of(row: &TapeRow) -> Stands {
    match row {
        TapeRow::Show(..) => Stands::Show,
        TapeRow::Group(group) if group.kind == Kind::Book => Stands::Book,
        _ => Stands::Tape,
    }
}

fn title_of(row: &TapeRow) -> String {
    match row {
        TapeRow::Show(show, _) => show.title.clone(),
        TapeRow::Group(group) => group.name.clone(),
        TapeRow::Tape(track) => track.title.clone(),
        TapeRow::Heading(_) => String::new(),
    }
}

/// The shelves of [parts] (LibraryScreen's `shelves`): the books first, then the shows, then the
/// other tapes; the books being read at the start of theirs, what has been heard to the end at
/// the end of each.
pub fn shelves_of(parts: &[(Part, Vec<TapeRow>)], places: &HashMap<String, TapePlace>) -> Vec<(Part, Vec<(TapeRow, Heard)>)> {
    [Part::Books, Part::Following, Part::Tapes]
        .into_iter()
        .filter_map(|key| {
            let (_, rows) = parts.iter().find(|(part, _)| *part == key)?;
            let items: Vec<(TapeRow, Heard)> = rows.iter().map(|row| (row.clone(), heard_of(&parts_of(row), places))).collect();
            let ordered = if key == Part::Books { reading_first(&items, |item| item.1) } else { finished_last(&items, |item| item.1) };
            (!ordered.is_empty()).then_some((key, ordered))
        })
        .collect()
}

/// A two-line title broken near its middle rather than with one word left on the second (the
/// phone's `textBreakStrategy="balanced"`): at the space nearest the middle where
/// it is long enough to want two lines on a spine [long] long, at the type's size [size].
pub fn balanced(title: &str, long: f32, size: f32) -> String {
    // A character of the spine's type is about half its size across.
    let fits = (long / (size * 0.55)).floor() as usize;
    let count = title.chars().count();
    if count <= fits {
        return title.to_string();
    }
    let middle = count / 2;
    let spaces: Vec<usize> = title.char_indices().filter(|(_, c)| *c == ' ').map(|(at, _)| at).collect();
    let Some(&at) = spaces.iter().min_by_key(|&&at| title[..at].chars().count().abs_diff(middle)) else { return title.to_string() };
    format!("{}\n{}", &title[..at], &title[at + 1..])
}

/// The cover of [tracks] made [side] points tall at the window's scale, from as many pixels
/// (wall::cover_pixels; covers::square_at, the large cover where the small one is too few).
fn cover_at(tracks: &[Track], side: f32) -> Option<Image> {
    let scale = SCALE.with(Cell::get);
    let pixels = crate::wall::cover_pixels(side, scale);
    let (_, root) = crate::songs::library();
    let held = crate::covers::held_now();
    let track = crate::covers::worn_most(tracks).or_else(|| tracks.iter().find(|t| held.contains_key(&t.id))).or(tracks.first())?;
    if let Some(made) = SHOWN.with(|shown| shown.borrow().covers.get(&(track.id.clone(), pixels)).cloned()) {
        return Some(made);
    }
    let cache = crate::places::cache_folder();
    let home = crate::places::home().join(root.trim_matches('/'));
    let picture = crate::covers::square_at(&cache, &home, track, pixels)?;
    let made = Image::from_rgb8(slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height()));
    SHOWN.with(|shown| shown.borrow_mut().covers.insert((track.id.clone(), pixels), made.clone()));
    Some(made)
}

fn cloth(title: &str, saturation: f64, lightness: f64) -> Color {
    let (r, g, b) = hsl(hue_of(title), saturation, lightness);
    Color::from_rgb_u8(r, g, b)
}

/// The bookcase laid out again at the width it was last given, with [parts] where they changed.
pub fn show(window: &AppWindow, parts: Option<&TapeView>, places: &HashMap<String, TapePlace>, chips: &[TapeChip]) {
    SCALE.with(|scale| scale.set(window.window().scale_factor()));
    if let Some(view) = parts {
        let said = super::said();
        SHOWN.with(|shown| {
            let mut shown = shown.borrow_mut();
            shown.parts = view.parts.clone();
            shown.titles = [said.following.clone(), said.books.clone(), said.tapes.clone()];
        });
    }
    let book = window.global::<Bookcase>();
    book.set_chips(ModelRc::new(VecModel::from(
        chips.iter().map(|chip| BookcaseChip { label: chip.label.clone(), count: chip.count.clone(), on: chip.on }).collect::<Vec<_>>(),
    )));
    let (parts, titles, width) = SHOWN.with(|shown| {
        let shown = shown.borrow();
        (shown.parts.clone(), shown.titles.clone(), shown.width)
    });
    let shelved = shelves_of(&parts, places);
    let shelves: Vec<Shelf> = shelved
        .iter()
        .map(|(part, items)| Shelf {
            key: format!("{part:?}"),
            title: titles[*part as usize].clone(),
            items: items
                .iter()
                .map(|(row, heard)| Item { kind: kind_of(row), key: title_of(row), parts: parts_of(row).len(), heard: *heard })
                .collect(),
        })
        .collect();
    let wide = if width > 0. { width - SIDES } else { 800. };
    let laid = lines_of(&shelves, wide);
    let said = super::said();
    // The song sounding now: one paused is carried on, not paused again (Pause stayed
    // Pause once paused).
    let playing_id = playing::playing_id().filter(|_| playing::is_sounding());
    let mut drawn = Vec::new();
    let mut kept = Vec::new();
    for line in &laid {
        match line {
            Line::Heading { shelf, first } => {
                drawn.push(ShelfLine { heading: shelves[*shelf].title.as_str().into(), first: *first, ..Default::default() });
                kept.push(Vec::new());
            }
            Line::Row { items, height, gap, last } => {
                let mut x = 0.;
                let mut things = Vec::new();
                let mut rows = Vec::new();
                for (n, placed) in items.iter().enumerate() {
                    if n > 0 {
                        x += gap;
                    }
                    x += placed.lean;
                    let (row, heard) = &shelved[placed.shelf].1[placed.at];
                    let tracks = parts_of(row);
                    let title = title_of(row);
                    let kind = kind_of(row);
                    let (fresh, line, said_as) = match kind {
                        Stands::Show => {
                            let line = crate::tapes::group_line(&tracks, places, true);
                            let fresh = if heard.fresh > 0 { said.podcasts.shelf_fresh(heard.fresh) } else { String::new() };
                            (fresh, said.series_count(tracks.len()), format!("{title}, {line}"))
                        }
                        Stands::Book => (String::new(), String::new(), format!("{title}, {}", crate::tapes::group_line(&tracks, places, false))),
                        Stands::Tape => (String::new(), String::new(), title.clone()),
                    };
                    let thing_kind = match kind {
                        Stands::Book if placed.front => 1,
                        Stands::Book => 0,
                        Stands::Show => 2,
                        Stands::Tape => 3,
                    };
                    // A show without a picture of its own has its first episode's.
                    let show_image = match row {
                        TapeRow::Show(show, _) => show.image.clone(),
                        _ => None,
                    };
                    let cover = match (&show_image, kind) {
                        (Some(_), Stands::Show) => None,
                        (_, Stands::Show) => cover_at(&tracks, bookcase::CASE_WIDE),
                        _ => cover_at(&tracks, placed.height),
                    };
                    let cover = match show_image {
                        Some(address) => Some(super::feeds::picture_at(&address, bookcase::CASE_WIDE)),
                        None => cover,
                    };
                    let on = playing_id.as_ref().is_some_and(|id| tracks.iter().any(|t| &t.id == id));
                    let across = if kind == Stands::Tape { placed.width - 16. } else { placed.width };
                    let long = if kind == Stands::Tape { placed.height - 16. - 8. } else { placed.height - 32. };
                    let size = if kind == Stands::Tape { 11. } else { 12.5 };
                    let title_drawn = if across >= 40. { balanced(&title, long, size) } else { title.clone() };
                    things.push(ShelfThing {
                        kind: thing_kind,
                        x,
                        width: placed.width,
                        height: placed.height,
                        lean: placed.lean > 0.,
                        title: title_drawn.into(),
                        said: said_as.into(),
                        covered: cover.is_some(),
                        cover: cover.unwrap_or_default(),
                        cloth: if kind == Stands::Tape { cloth(&title, 55., 42.) } else { cloth(&title, 40., 30.) },
                        share: heard.share as f32,
                        begun: heard.begun && !heard.finished,
                        line: line.into(),
                        fresh: fresh.into(),
                        carries: !tracks.is_empty() && (kind == Stands::Show || (kind == Stands::Book && reading(heard))),
                        playing: on,
                        carry_said: SharedString::from(if on { window.global::<crate::Words>().get_say().pause.to_string() } else { said.carry_on.clone() }),
                    });
                    rows.push((row.clone(), tracks));
                    x += placed.width;
                }
                drawn.push(ShelfLine {
                    heading: SharedString::new(),
                    first: false,
                    last: *last,
                    height: *height,
                    things: ModelRc::new(VecModel::from(things)),
                });
                kept.push(rows);
            }
        }
    }
    SHOWN.with(|shown| shown.borrow_mut().lines = kept);
    book.set_lines(ModelRc::new(VecModel::from(drawn)));
}

/// The width the bookcase has, told: laid out again where it changed.
pub fn sized(window: &AppWindow, width: f32, places: &HashMap<String, TapePlace>, chips: &[TapeChip]) {
    let changed = SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        let changed = (shown.width - width).abs() > 0.5;
        shown.width = width;
        changed
    });
    if changed {
        show(window, None, places, chips);
    }
}

/// The row and the parts of the thing at [at] on [line].
pub fn thing_at(line: usize, at: usize) -> Option<(TapeRow, Vec<Track>)> {
    SHOWN.with(|shown| shown.borrow().lines.get(line)?.get(at).cloned())
}

/// What a thing's button carries on with (carryOnShelf): the part it was left at; a show's, the
/// one part way through or the newest not heard; a book's, its first not heard.
pub fn carried_on(line: usize, at: usize, places: &HashMap<String, TapePlace>) -> Option<(Track, bool)> {
    let (row, tracks) = thing_at(line, at)?;
    let show = matches!(row, TapeRow::Show(..));
    next_to_play(&tracks, places, !show).cloned().map(|track| (track, show))
}

/// The covers made let go of (the library's covers made again, or the bookcase gone).
pub fn forget_covers() {
    SHOWN.with(|shown| shown.borrow_mut().covers.clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long title broken at the space nearest its middle; a short one left on one line.
    #[test]
    fn two_lines_are_broken_in_the_middle() {
        assert_eq!(balanced("Short", 100., 12.5), "Short");
        assert_eq!(balanced("The Very Long Name of a Book on Tape", 100., 12.5), "The Very Long Name\nof a Book on Tape");
        assert_eq!(balanced("Unbreakablelongnamewithoutspaces", 60., 12.5), "Unbreakablelongnamewithoutspaces");
    }
}

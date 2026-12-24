//! The tapes as a bookcase, laid out (the phone's TapeShelves.tsx, "a physical
//! feel"): how tall and how thick each thing on a shelf stands, the books spine out as tall as
//! they are long and as thick as they have parts, a book being read face out, a followed show in
//! its case, a tape's case spine out; and the shelves laid on planks across the width there is,
//! each run on to the next plank where the one before is full, the last book of a shelf with
//! room beside it leaning on the one before. What it stands in each shelf's order is shelves.rs;
//! the drawing is the window's (ui/bookcase.slint). Every measure is the phone's, by its name.

use super::shelves::{Heard, reading};

/// The phone's measures this is laid out by (SHELF_COVER, SPACE).
const SHELF_COVER: f32 = 116.;
const XXS: f32 = 2.;
const XS: f32 = 4.;
const S: f32 = 8.;
const M: f32 = 12.;
const L: f32 = 16.;
const XL: f32 = 24.;
/// A line of the label's type (lineFor(TYPE.label)).
const LABEL_LINE: f32 = 15.;

/// A book of an hour or less is this tall, of thirty hours or more the tallest; in between by the
/// hours' logarithm, as a shelf of real ones looks.
pub const BOOK_SHORT: f32 = SHELF_COVER;
pub const BOOK_TALL: f32 = 186.; // Math.round(SHELF_COVER * 1.6)
const BOOK_LONGEST_HOURS: f64 = 30.;
/// A book of one part is this thick, of forty or more the thickest.
pub const BOOK_THIN: f32 = XL + S;
pub const BOOK_THICK: f32 = BOOK_THIN + XL + XS;
const BOOK_MOST_PARTS: usize = 40;
/// A book face out is as tall as it would stand and this much as wide.
pub const FRONT_SHAPE: f32 = 0.78;
/// How far the last book of a shelf with room beside it leans on the one before.
pub const LEAN_DEGREES: f32 = 7.;
/// A show's case, face out: its picture across, the window of its reels and its count under that.
pub const CASE_WIDE: f32 = 95.; // Math.round(SHELF_COVER * 0.82)
pub const CASE_PAD: f32 = XS + XXS;
pub const REELS: f32 = L + XS;
pub const CASE_TALL: f32 = CASE_WIDE + REELS + LABEL_LINE + XS;
/// A tape's case spine out; a folder of several is thicker by its parts.
pub const SPINE_WIDE: f32 = SHELF_COVER / 2.;
pub const SPINE_TALL: f32 = SHELF_COVER;
/// Above the tallest thing on a shelf: the room a ribbon or a note stands up into.
pub const HEADROOM: f32 = L;
pub const PLANK: f32 = S;
/// The case's sides and the padding of a shelf: the width the things have is the width less these
/// (`width - 2 * (SPACE.s + SPACE.l)`).
pub const SIDES: f32 = 2. * (S + L);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Book,
    Show,
    Tape,
}

/// One thing on a shelf (ShelfItem) as far as its place is concerned.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub key: String,
    pub parts: usize,
    pub heard: Heard,
}

/// A shelf and what stands on it, in its order (Shelf).
#[derive(Debug, Clone, PartialEq)]
pub struct Shelf {
    pub key: String,
    pub title: String,
    pub items: Vec<Item>,
}

/// One thing where it stands (Placed): its index on its shelf, its size and how far it leans.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub shelf: usize,
    pub at: usize,
    pub width: f32,
    pub height: f32,
    pub lean: f32,
    /// Stands face out: a book being read.
    pub front: bool,
}

/// A line of the bookcase (Line): a shelf's heading, or a plank with what stands on it.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Heading { shelf: usize, first: bool },
    Row { items: Vec<Placed>, height: f32, gap: f32, last: bool },
}

/// How big [item] stands (sizeOf).
pub fn size_of(item: &Item) -> (f32, f32) {
    if item.kind == Kind::Show {
        return (CASE_WIDE, CASE_TALL);
    }
    let parts = item.parts.min(BOOK_MOST_PARTS).max(1);
    if item.kind == Kind::Tape {
        return (SPINE_WIDE + (parts - 1).min(4) as f32 * XS, SPINE_TALL);
    }
    let hours = item.heard.seconds / 3600.;
    let tall = ((1. + hours).log2() / (1. + BOOK_LONGEST_HOURS).log2()).min(1.) as f32;
    let height = (BOOK_SHORT + (BOOK_TALL - BOOK_SHORT) * tall).round();
    if reading(&item.heard) {
        return ((height * FRONT_SHAPE).round(), height);
    }
    ((BOOK_THIN + (BOOK_THICK - BOOK_THIN) * (parts - 1) as f32 / (BOOK_MOST_PARTS - 1) as f32).round(), height)
}

/// The room between the things of a shelf: cases apart, books close, tapes between.
fn gap_of(first: Option<&Item>) -> f32 {
    match first.map(|item| item.kind) {
        Some(Kind::Show) => M,
        Some(Kind::Book) => XXS,
        _ => S,
    }
}

/// The shelves laid on planks [wide] across (linesOf; [wide] is the list's width less SIDES).
pub fn lines_of(shelves: &[Shelf], wide: f32) -> Vec<Line> {
    let mut lines = Vec::new();
    for (at, shelf) in shelves.iter().enumerate() {
        if shelf.items.is_empty() {
            continue;
        }
        lines.push(Line::Heading { shelf: at, first: at == 0 });
        let gap = gap_of(shelf.items.first());
        let mut row: Vec<Placed> = Vec::new();
        let mut used = 0.;
        let close = |row: &mut Vec<Placed>, used: &mut f32, lines: &mut Vec<Line>| {
            if row.is_empty() {
                return;
            }
            let height = row.iter().map(|one| one.height).fold(0., f32::max);
            lines.push(Line::Row { items: std::mem::take(row), height, gap, last: false });
            *used = 0.;
        };
        for (index, item) in shelf.items.iter().enumerate() {
            let (width, height) = size_of(item);
            let needs = if row.is_empty() { 0. } else { gap } + width;
            if !row.is_empty() && used + needs > wide {
                close(&mut row, &mut used, &mut lines);
            }
            row.push(Placed { shelf: at, at: index, width, height, lean: 0., front: item.kind == Kind::Book && reading(&item.heard) });
            used += if row.len() > 1 { gap } else { 0. } + width;
        }
        // The last book of a shelf with room beside it leans on the one before it, as one does.
        if row.len() > 1
            && let Some(leaner) = row.last_mut()
        {
            let item = &shelf.items[leaner.at];
            if item.kind == Kind::Book && !reading(&item.heard) {
                let lean = (leaner.height * LEAN_DEGREES.to_radians().sin()).ceil();
                if used + lean <= wide {
                    leaner.lean = lean;
                }
            }
        }
        close(&mut row, &mut used, &mut lines);
    }
    if let Some(Line::Row { last, .. }) = lines.last_mut() {
        *last = true;
    }
    lines
}

/// The colour of a book's cloth or a tape's label for [title], the same every time it is drawn
/// (hueOf): its hue drawn by chance from its name, at the phone's saturation and lightness.
pub fn hue_of(title: &str) -> f64 {
    (crate::discover::chance::seeded_random(title)() * 360.).round()
}

/// `hsl(h, s%, l%)` as red, green and blue, nought to 255, as CSS works it out.
pub fn hsl(hue: f64, saturation: f64, lightness: f64) -> (u8, u8, u8) {
    let (s, l) = (saturation / 100., lightness / 100.);
    let a = s * l.min(1. - l);
    let channel = |n: f64| {
        let k = (n + hue / 30.) % 12.;
        let value = l - a * (k - 3.).min(9. - k).clamp(-1., 1.);
        (value * 255.).round().clamp(0., 255.) as u8
    };
    (channel(0.), channel(8.), channel(4.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(seconds: f64, begun: bool, finished: bool) -> Heard {
        Heard { share: if begun { 0.4 } else { 0. }, begun, finished, fresh: 0, seconds }
    }

    fn item(kind: Kind, parts: usize, heard: Heard) -> Item {
        Item { kind, key: format!("{kind:?}{parts}"), parts, heard }
    }

    /// Every size as the phone's sizeOf makes it: a book of an hour or less the shortest, of thirty
    /// hours the tallest, by the hours' logarithm between; one part the thinnest, forty the
    /// thickest; a book being read face out as wide as 0.78 of its height; a show's case; a tape's
    /// spine thicker by its parts, up to four more.
    #[test]
    fn things_stand_as_tall_and_thick_as_the_phones() {
        assert_eq!((BOOK_TALL, CASE_WIDE, CASE_TALL, BOOK_THIN, BOOK_THICK), ((116f32 * 1.6).round(), (116f32 * 0.82).round(), 134., 32., 60.));
        assert_eq!(size_of(&item(Kind::Book, 1, heard(0., false, false))), (32., 116.));
        assert_eq!(size_of(&item(Kind::Book, 40, heard(30. * 3600., false, false))), (60., 186.));
        assert_eq!(size_of(&item(Kind::Book, 400, heard(300. * 3600., false, false))), (60., 186.));
        // Ten hours: log2(11) / log2(31) of the way, 0.6983 → 116 + 70 × that.
        assert_eq!(size_of(&item(Kind::Book, 20, heard(10. * 3600., false, false))).1, 165.);
        assert_eq!(size_of(&item(Kind::Book, 20, heard(10. * 3600., false, false))).0, (32f32 + 28. * 19. / 39.).round());
        assert_eq!(size_of(&item(Kind::Book, 3, heard(10. * 3600., true, false))), ((165f32 * 0.78).round(), 165.));
        // Heard to the end, it stands spine out again.
        assert_eq!(size_of(&item(Kind::Book, 3, heard(10. * 3600., true, true))).0, (32f32 + 28. * 2. / 39.).round());
        assert_eq!(size_of(&item(Kind::Show, 12, heard(0., false, false))), (95., 134.));
        assert_eq!(size_of(&item(Kind::Tape, 1, heard(0., false, false))), (58., 116.));
        assert_eq!(size_of(&item(Kind::Tape, 9, heard(0., false, false))), (58. + 16., 116.));
    }

    /// A shelf runs on to the next plank where the one before is full, each plank as tall as its
    /// tallest; the last book of a plank with room beside it leans; the last plank is the last.
    #[test]
    fn shelves_run_on_to_the_next_plank() {
        let books: Vec<Item> = (0..5).map(|_| item(Kind::Book, 1, heard(0., false, false))).collect();
        let shows = vec![item(Kind::Show, 3, heard(0., false, false)); 3];
        let shelves = [
            Shelf { key: "books".into(), title: "Books".into(), items: books },
            Shelf { key: "none".into(), title: "None".into(), items: Vec::new() },
            Shelf { key: "series".into(), title: "Following".into(), items: shows },
        ];
        // Books 32 wide, 2 apart: three take 100, a fourth would need 134.
        let lines = lines_of(&shelves, 120.);
        let kinds: Vec<String> = lines
            .iter()
            .map(|line| match line {
                Line::Heading { shelf, first } => format!("h{shelf}{}", if *first { "!" } else { "" }),
                Line::Row { items, .. } => format!("r{}", items.len()),
            })
            .collect();
        assert_eq!(kinds, ["h0!", "r3", "r2", "h2", "r1", "r1", "r1"]);
        let Line::Row { items, gap, .. } = &lines[1] else { panic!() };
        assert_eq!(*gap, 2.);
        // A full plank has no room to lean in; the second, of two, has.
        assert_eq!(items[2].lean, 0.);
        let Line::Row { items, .. } = &lines[2] else { panic!() };
        assert_eq!(items[1].lean, (116f32 * 7f32.to_radians().sin()).ceil());
        let Line::Row { gap, last, height, .. } = &lines[6] else { panic!() };
        assert_eq!((*gap, *last, *height), (12., true, 134.));
        assert!(lines.iter().filter(|line| matches!(line, Line::Row { last: true, .. })).count() == 1);
    }

    /// The cloth's colour, as CSS makes `hsl()`: the same for the same name.
    #[test]
    fn colours_as_css_makes_them() {
        assert_eq!(hsl(0., 100., 50.), (255, 0, 0));
        assert_eq!(hsl(120., 100., 25.), (0, 128, 0));
        assert_eq!(hsl(210., 40., 30.), (46, 77, 107));
        assert_eq!(hue_of("A Book"), hue_of("A Book"));
        assert!((0. ..=360.).contains(&hue_of("Another")));
    }
}

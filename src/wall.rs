//! A wall of covers worked out (the phone's `wall.ts`, whole): which entries are in which row,
//! how big everything is for a width, which cover of a row a point is on; and the levels a list
//! is pinched out into (`WALL_COLUMNS`, `ZoomStack` in CoverGrid.tsx), the entry under the
//! fingers kept where it is from one level to the next (`entryAt`/`bring`). On the desktop the
//! fingers are Ctrl and the wheel, or a pinch on a touch screen; and the other way from the list,
//! which the phone has no step for, the list itself made larger (`LIST_GROWN`).

/// Between the wall and the sides of the screen.
pub const WALL_PAD: f32 = 12.;
/// Between its covers.
pub const WALL_GAP: f32 = 6.;
/// Between the covers of the walls of thirteen and twenty-one, where six would be half a cover.
pub const WALL_NARROW_GAP: f32 = 2.;
/// From how many to a row the covers are too small to be pressed one by one: the row is pressed,
/// and where.
pub const WALL_DENSE: usize = 13;

/// The levels a list is pinched out into, as many covers to a row as each says: nought, the
/// list itself (the phone's WALL_COLUMNS in components/looks/shared.ts).
pub const WALL_COLUMNS: [usize; 6] = [0, 3, 5, 8, 13, 21];
pub const LAST_LEVEL: i32 = WALL_COLUMNS.len() as i32 - 1;

/// The list made larger, the other way from the walls: at the levels under nought, -1 the first, its rows (their height, cover,
/// writing and room) this much larger than the phone's, the largest twice as large, which reads
/// from across a room on a big screen. The phone has no such steps and reads a level under nought
/// as its list (asZoom), so the shared setting stays one it takes.
pub const LIST_GROWN: [f32; 3] = [1.25, 1.5, 2.];
pub const FIRST_LEVEL: i32 = -(LIST_GROWN.len() as i32);

/// A level as it is kept (the phone's asZoom, and the larger lists under nought): a whole number
/// of the levels there are, else the list.
pub fn as_zoom(value: Option<&str>) -> i32 {
    value
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|n| n.fract() == 0. && *n >= FIRST_LEVEL as f64 && *n <= LAST_LEVEL as f64)
        .map_or(0, |n| n as i32)
}

/// How many covers stand across a line at [level]: none for the list, however large.
pub fn columns_at(level: i32) -> usize {
    WALL_COLUMNS[level.clamp(0, LAST_LEVEL) as usize]
}

/// How much larger than the phone's the list's rows are at [level]: as they are from nought up.
pub fn grown_at(level: i32) -> f32 {
    if level >= 0 { 1. } else { LIST_GROWN[((-level - 1) as usize).min(LIST_GROWN.len() - 1)] }
}

/// How many pixels across a cover drawn [drawn] across is made, on a screen of [scale] pixels to
/// the window's unit: never fewer than it covers (the wall of three drew the 128-pixel
/// small cover at three to six times its size, soft), in steps of sixteen so that a window a
/// little wider is not every cover made again.
pub fn cover_pixels(drawn: f32, scale: f32) -> u32 {
    (((drawn * scale).max(1.) / 16.).ceil() * 16.) as u32
}

/// A row of a wall: a heading, or the entries in it, each with its place in the list.
#[derive(Debug, Clone, PartialEq)]
pub enum WallRow<T> {
    Head { key: String, label: String },
    Row { key: String, label: String, cells: Vec<(T, usize)> },
}

/// The rows of a wall [columns] across (wallRows): the entries in their order, a new row begun
/// under a heading of its own wherever [section_of] says another one. And for each entry, by its
/// place in the list, which row it is in.
pub fn wall_rows<T: Clone>(
    items: &[T],
    columns: usize,
    section_of: Option<&dyn Fn(&T) -> String>,
    label_of: Option<&dyn Fn(&T, usize) -> String>,
) -> (Vec<WallRow<T>>, Vec<usize>) {
    let mut rows: Vec<WallRow<T>> = Vec::new();
    let mut row_of = vec![0; items.len()];
    let mut section: Option<String> = None;
    let mut cells: Vec<(T, usize)> = Vec::new();
    let flush = |cells: &mut Vec<(T, usize)>, rows: &mut Vec<WallRow<T>>, row_of: &mut Vec<usize>, section: &Option<String>| {
        if let Some((first, at)) = cells.first().cloned() {
            for (_, one) in cells.iter() {
                row_of[*one] = rows.len();
            }
            let label = section.clone().or_else(|| label_of.map(|of| of(&first, at))).unwrap_or_default();
            rows.push(WallRow::Row { key: format!("r{at}"), label, cells: std::mem::take(cells) });
        }
        cells.clear();
    };
    for (at, item) in items.iter().enumerate() {
        if let Some(section_of) = section_of {
            let here = section_of(item);
            if section.as_deref() != Some(here.as_str()) {
                flush(&mut cells, &mut rows, &mut row_of, &section);
                section = Some(here.clone());
                rows.push(WallRow::Head { key: format!("h{at}"), label: here });
            }
        }
        cells.push((item.clone(), at));
        if cells.len() == columns {
            flush(&mut cells, &mut rows, &mut row_of, &section);
        }
    }
    flush(&mut cells, &mut rows, &mut row_of, &section);
    (rows, row_of)
}

/// How big a wall's parts are (WallMeasure).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallMeasure {
    pub columns: usize,
    /// Whether each cover has its name under it.
    pub named: bool,
    /// Whether a row is pressed as one: see [WALL_DENSE].
    pub dense: bool,
    pub gap: f32,
    /// A cover's side.
    pub cell: f32,
    pub row_height: f32,
    pub head_height: f32,
}

/// A wall [columns] across measured for a [width] (wallMeasure). The names under each cover as
/// tall as the size of type makes them ([font_scale]); not dense with a screen reader on
/// ([reader]): a row that is one press is no cover at all to a reader.
pub fn wall_measure(columns: usize, width: f32, font_scale: f32, detailed: bool, reader: bool) -> WallMeasure {
    let named = columns <= 3;
    let dense = columns >= WALL_DENSE && !reader;
    let gap = if dense { WALL_NARROW_GAP } else { WALL_GAP };
    let cell = if width > 0. { (width - WALL_PAD * 2. - gap * (columns as f32 - 1.)) / columns as f32 } else { 0. };
    let lines = font_scale.min(2.);
    WallMeasure {
        columns,
        named,
        dense,
        gap,
        cell,
        row_height: cell + if named { ((if detailed { 40. } else { 24. }) * lines).ceil() } else { gap },
        head_height: if columns >= 8 { 34. } else { 42. },
    }
}

/// Which cover of a row a point across it is on (wallCellAt).
pub fn wall_cell_at(measure: &WallMeasure, x: f32) -> usize {
    let at = ((x - WALL_PAD) / (measure.cell + measure.gap).max(1.)).floor();
    at.max(0.).min(measure.columns as f32 - 1.) as usize
}

/// A level laid out as the phone's GridLevel lays one out (its `offsets`): its rows one under
/// another from [top], a heading [head_height] tall and a row of covers [row_height]; the list a
/// level of one entry to a row and no headings. What a pinch asks of a level (entryAt, bring) is
/// answered from it, and which rows are in sight.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Laid {
    pub top: f32,
    pub row_height: f32,
    pub head_height: f32,
    /// Where each row begins down the content.
    offsets: Vec<f32>,
    /// Each row's entries, as the place of its first and how many: a heading has none.
    spans: Vec<(usize, usize)>,
    /// The row each entry is in (wallRows' rowOf).
    row_of: Vec<usize>,
    /// Where the last row ends.
    end: f32,
}

impl Laid {
    /// [rows] as wallRows made them, with where each entry is ([row_of]).
    pub fn of<T>(rows: &[WallRow<T>], row_of: &[usize], top: f32, row_height: f32, head_height: f32) -> Laid {
        let mut offsets = Vec::with_capacity(rows.len());
        let mut spans = Vec::with_capacity(rows.len());
        let mut y = top;
        for row in rows {
            offsets.push(y);
            match row {
                WallRow::Head { .. } => {
                    spans.push((0, 0));
                    y += head_height;
                }
                WallRow::Row { cells, .. } => {
                    spans.push((cells.first().map_or(0, |(_, at)| *at), cells.len()));
                    y += row_height;
                }
            }
        }
        Laid { top, row_height, head_height, offsets, spans, row_of: row_of.to_vec(), end: y }
    }

    /// The list: [count] rows of one entry each, [row_height] tall.
    pub fn list(count: usize, top: f32, row_height: f32) -> Laid {
        Laid {
            top,
            row_height,
            head_height: row_height,
            offsets: (0..count).map(|at| top + at as f32 * row_height).collect(),
            spans: (0..count).map(|at| (at, 1)).collect(),
            row_of: (0..count).collect(),
            end: top + count as f32 * row_height,
        }
    }

    /// The list as blocks of heights of their own, one entry each ([heights]): the records with
    /// their songs beside them (Albums as each record with its songs).
    pub fn blocks(heights: &[f32], top: f32) -> Laid {
        let mut offsets = Vec::with_capacity(heights.len());
        let mut y = top;
        for height in heights {
            offsets.push(y);
            y += height;
        }
        let row_height = heights.first().copied().unwrap_or(0.);
        Laid {
            top,
            row_height,
            head_height: row_height,
            offsets,
            spans: (0..heights.len()).map(|at| (at, 1)).collect(),
            row_of: (0..heights.len()).collect(),
            end: y,
        }
    }

    /// How tall [row] is: to where the next begins, or the end.
    pub fn height_of(&self, row: usize) -> f32 {
        self.offsets.get(row + 1).copied().unwrap_or(self.end) - self.top_of(row)
    }

    pub fn rows(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_head(&self, row: usize) -> bool {
        self.spans.get(row).is_some_and(|(_, count)| *count == 0)
    }

    /// The place of [row]'s first entry and how many it has.
    pub fn span(&self, row: usize) -> (usize, usize) {
        self.spans.get(row).copied().unwrap_or((0, 0))
    }

    /// Where [row] begins down the content.
    pub fn top_of(&self, row: usize) -> f32 {
        self.offsets.get(row).copied().unwrap_or(self.end)
    }

    /// The row at a point of the content: the last to begin at or above it (rowAtContent).
    pub fn row_at_content(&self, y: f32) -> usize {
        self.offsets.partition_point(|&top| top <= y).saturating_sub(1)
    }

    /// The entry at a point of the screen, the content scrolled [offset] down (entryAt): the row
    /// under it, past a heading to the row after it, and in it the [column] the point is across.
    pub fn entry_at(&self, offset: f32, y: f32, column: usize) -> usize {
        if self.offsets.is_empty() {
            return 0;
        }
        let mut row = self.row_at_content(offset + y);
        while self.is_head(row) && row < self.rows() - 1 {
            row += 1;
        }
        let (first, count) = self.span(row);
        if count == 0 { 0 } else { first + column.min(count - 1) }
    }

    /// Where the content is scrolled to have [entry]'s row at [y] of the screen (bring): its
    /// middle there, as far as the top allows.
    pub fn bring(&self, entry: usize, y: f32) -> f32 {
        let Some(last) = self.row_of.len().checked_sub(1) else { return 0. };
        let row = self.row_of[entry.min(last)];
        (self.top_of(row) + self.row_height / 2. - y).max(0.)
    }

    /// Where [entry]'s row begins down the content.
    pub fn top_of_entry(&self, entry: usize) -> f32 {
        let Some(last) = self.row_of.len().checked_sub(1) else { return self.top };
        self.top_of(self.row_of[entry.min(last)])
    }

    /// How many entries a row holds at most (one in the list).
    pub fn across(&self) -> usize {
        self.spans.iter().map(|(_, count)| *count).max().unwrap_or(1).max(1)
    }

    /// How tall the whole level is, [below] under its last row.
    pub fn height(&self, below: f32) -> f32 {
        self.end + below
    }

    /// The rows in sight of the content from [from] to [to], from the first to before the last.
    pub fn rows_between(&self, from: f32, to: f32) -> (usize, usize) {
        let first = self.row_at_content(from);
        let end = self.offsets.partition_point(|&top| top < to);
        (first.min(self.rows()), end.max(first).min(self.rows()))
    }
}

/// How far the fingers go, apart or together, for the first step of a pinch: about an eighth, so
/// that it answers at once (STEP_AT).
const STEP_AT: f32 = 1.12;
/// And for each step after it in the same pinch: about a quarter (STEP_ON).
const STEP_ON: f32 = 1.25;

/// A pinch as it goes (ZoomStack's onStart/onUpdate): nothing while the fingers are short of a
/// step, and as soon as they have gone far enough the next level, as many steps in one pinch as
/// the fingers go.
#[derive(Debug, Clone, Copy)]
pub struct Pinch {
    base: f32,
    stepped: bool,
}

impl Pinch {
    pub fn start(scale: f32) -> Pinch {
        Pinch { base: scale, stepped: false }
    }

    /// The pinch come to [scale] at [level]: the level it steps to, if it does.
    pub fn update(&mut self, scale: f32, level: i32) -> Option<i32> {
        let ratio = scale / self.base;
        let at = if self.stepped { STEP_ON } else { STEP_AT };
        let next = if ratio <= 1. / at && level < LAST_LEVEL {
            level + 1
        } else if ratio >= at && level > FIRST_LEVEL {
            level - 1
        } else {
            return None;
        };
        self.base = scale;
        self.stepped = true;
        Some(next)
    }
}

/// Ctrl and the wheel, the desktop's pinch: a level for each notch, towards the list as the wheel
/// turns up (as a page is made larger), a touchpad's small turns gathered into notches.
#[derive(Debug, Default, Clone, Copy)]
pub struct Wheel {
    gathered: f32,
}

impl Wheel {
    /// The wheel turned [notches] (up positive; a touchpad's pixels as parts of one): how many
    /// levels to step, more covers to a row positive.
    pub fn turn(&mut self, notches: f32) -> i32 {
        self.gathered += notches;
        let whole = self.gathered.trunc();
        self.gathered -= whole;
        -(whole as i32)
    }
}

/// The level [steps] on from [level], within the levels there are.
pub fn stepped(level: i32, steps: i32) -> i32 {
    level.saturating_add(steps).clamp(FIRST_LEVEL, LAST_LEVEL)
}

/// Where a page scrolled [offset] down and [seen] tall goes for a row from [top] to [bottom] of
/// its content to be in sight: [under] of its top behind the bar over it, [over] of its foot
/// behind what is along the foot. Where it is when the row is in sight already, else the least
/// move that brings it (a row taller than the room, its top).
pub fn in_sight(offset: f32, seen: f32, under: f32, over: f32, top: f32, bottom: f32) -> f32 {
    let (first, last) = (offset + under, offset + seen - over);
    if top < first || bottom - top > last - first {
        (top - under).max(0.)
    } else if bottom > last {
        bottom - seen + over
    } else {
        offset
    }
}

/// How far down the page is after a step to another level where a heading stands over the rows,
/// [head] tall (the Tracks view's shelves; ZoomPage's `aim`): while any of the heading is in sight
/// (the page [offset] short of [head]) the page stays where it is and the rows change under it,
/// from their top; otherwise it goes to [brought] (the entry kept where it was), but never back up
/// to where the heading shows, nor past [most], how far the new level lets it go.
pub fn under_head(offset: f32, head: f32, brought: f32, most: f32) -> f32 {
    let to = if offset < head { offset } else { brought.max(head) };
    to.min(most).max(0.)
}

/// Whether a step at [offset] under a heading [head] tall keeps the page where it is (the heading
/// in sight), its rows changing from their first entry rather than about the one under the
/// pointer (ZoomPage's `aim`: entry 0 then).
pub fn head_in_sight(offset: f32, head: f32) -> bool {
    offset < head
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row in sight leaves the page where it is; one above it, under the bar, brings it down to
    /// just below the bar; one below, up to just above the foot; one taller than the room, its top.
    #[test]
    fn a_row_is_brought_into_sight_by_the_least_move() {
        assert_eq!(in_sight(100., 500., 60., 40., 300., 350.), 100.);
        assert_eq!(in_sight(100., 500., 60., 40., 120., 170.), 60.);
        assert_eq!(in_sight(100., 500., 60., 40., 580., 630.), 170.);
        assert_eq!(in_sight(100., 500., 60., 40., 20., 70.), 0.);
        assert_eq!(in_sight(100., 500., 60., 40., 300., 1000.), 240.);
        let laid = Laid::list(10, 50., 20.);
        assert_eq!((laid.top_of_entry(3), laid.top_of_entry(99), laid.across()), (110., 230., 1));
        // Blocks of their own heights: each where the ones above end, found under a point.
        let blocks = Laid::blocks(&[100., 40., 60.], 10.);
        assert_eq!((blocks.top_of(2), blocks.height_of(1), blocks.height_of(2), blocks.height(5.)), (150., 40., 60., 215.));
        assert_eq!((blocks.entry_at(0., 120., 0), blocks.entry_at(0., 160., 0), blocks.rows_between(0., 130.)), (1, 2, (0, 2)));
    }

    #[test]
    fn a_step_under_a_heading_keeps_to_the_phones_page() {
        // No heading: wherever the entry is brought, within the page.
        assert_eq!(under_head(500., 0., 820., 2000.), 820.);
        assert_eq!(under_head(500., 0., 820., 600.), 600.);
        // The heading in sight, even a line of it: the page stays.
        assert!(head_in_sight(0., 900.) && head_in_sight(899., 900.) && !head_in_sight(900., 900.));
        assert_eq!(under_head(300., 900., 4000., 9000.), 300.);
        assert_eq!(under_head(300., 900., 4000., 200.), 200., "but within the new level's page");
        // Out of sight: the entry brought, never back above the heading's end.
        assert_eq!(under_head(1200., 900., 4000., 9000.), 4000.);
        assert_eq!(under_head(1200., 900., 100., 9000.), 900.);
        assert_eq!(under_head(1200., 900., 100., 500.), 500.);
    }

    fn phone() -> serde_json::Value {
        serde_json::from_str(include_str!("../data/wall.json")).expect("data/wall.json reads")
    }

    fn close(a: f32, b: f64) -> bool {
        (a as f64 - b).abs() < 1e-3
    }

    /// Every level's measure for the phone's widths and type sizes, as wallMeasure gives them.
    #[test]
    fn measures_a_wall_as_the_phone_does() {
        for case in phone()["measures"].as_array().unwrap() {
            let ask = &case["ask"];
            let ours = wall_measure(
                ask["columns"].as_u64().unwrap() as usize,
                ask["width"].as_f64().unwrap() as f32,
                ask["fontScale"].as_f64().unwrap() as f32,
                ask["detailed"].as_bool().unwrap(),
                ask["reader"].as_bool().unwrap(),
            );
            let theirs = &case["measure"];
            assert_eq!(ours.columns as u64, theirs["columns"].as_u64().unwrap(), "{ask}");
            assert_eq!(ours.named, theirs["named"].as_bool().unwrap(), "{ask}");
            assert_eq!(ours.dense, theirs["dense"].as_bool().unwrap(), "{ask}");
            for (field, value) in [("gap", ours.gap), ("cell", ours.cell), ("rowHeight", ours.row_height), ("headHeight", ours.head_height)] {
                assert!(close(value, theirs[field].as_f64().unwrap()), "{ask} {field}: {value} against {}", theirs[field]);
            }
            for (x, cell) in case["cells"].as_array().unwrap().iter().map(|pair| (pair[0].as_f64().unwrap(), pair[1].as_u64().unwrap())) {
                assert_eq!(wall_cell_at(&ours, x as f32) as u64, cell, "{ask} at {x}");
            }
        }
    }

    /// The rows of a wall, with headings and without, and where each entry is.
    #[test]
    fn makes_the_rows_the_phone_makes() {
        for case in phone()["rows"].as_array().unwrap() {
            let items: Vec<String> = case["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            let columns = case["columns"].as_u64().unwrap() as usize;
            let sectioned = case["sectioned"].as_bool().unwrap();
            let section = |item: &String| item.chars().next().map(String::from).unwrap_or_default();
            let label = |item: &String, at: usize| format!("{item}@{at}");
            let (rows, row_of) = wall_rows(&items, columns, if sectioned { Some(&section) } else { None }, Some(&label));
            let ours: Vec<serde_json::Value> = rows
                .iter()
                .map(|row| match row {
                    WallRow::Head { key, label } => serde_json::json!({ "kind": "head", "key": key, "label": label }),
                    WallRow::Row { key, label, cells } => serde_json::json!({
                        "kind": "row", "key": key, "label": label,
                        "cells": cells.iter().map(|(item, at)| serde_json::json!({ "item": item, "at": at })).collect::<Vec<_>>(),
                    }),
                })
                .collect();
            assert_eq!(serde_json::Value::from(ours), case["out"]["rows"], "{case}");
            assert_eq!(serde_json::json!(row_of), case["out"]["rowOf"], "{case}");
        }
    }

    /// The letter a song stands under on the wall of songs by name (letterLabel).
    #[test]
    fn files_a_song_under_the_phones_letter() {
        for pair in phone()["labels"].as_array().unwrap() {
            let name = pair[0].as_str().unwrap();
            assert_eq!(crate::order::letter_label(name), pair[1].as_str().unwrap(), "{name:?}");
        }
    }

    #[test]
    fn reads_a_level_as_the_phone_does() {
        for (said, level) in [(None, 0), (Some("3"), 3), (Some("5"), 5), (Some("6"), 0), (Some("2.5"), 0), (Some("x"), 0)] {
            assert_eq!(as_zoom(said), level, "{said:?}");
        }
        // The larger lists, which the phone reads as its list.
        for (said, level) in [(Some("-1"), -1), (Some("-3"), -3), (Some("-4"), 0), (Some("-1.5"), 0)] {
            assert_eq!(as_zoom(said), level, "{said:?}");
        }
    }

    /// Every level's covers are made from at least as many pixels as they cover, at any width
    /// and on any screen: the walls' cells, and the list's cover at each of its sizes.
    #[test]
    fn every_cover_is_made_from_enough_pixels() {
        // The phone's ROW_COVER, the list's cover at its own size.
        const ROW_COVER: f32 = 46.;
        for scale in [1., 1.25, 1.5, 2., 3.] {
            for width in [320., 640., 900., 1200., 1600., 2560., 3840.] {
                for level in FIRST_LEVEL..=LAST_LEVEL {
                    let drawn = if level <= 0 { ROW_COVER * grown_at(level) } else { wall_measure(columns_at(level), width, 1., true, false).cell };
                    let made = cover_pixels(drawn, scale);
                    assert!(made as f32 >= drawn * scale, "level {level}, {width} wide at {scale}: {made} for {}", drawn * scale);
                    assert!((made as f32) < drawn * scale + 16., "level {level}: no more than a step over");
                }
            }
        }
        assert_eq!(grown_at(0), 1.);
        assert_eq!(grown_at(4), 1.);
        assert_eq!(grown_at(FIRST_LEVEL), 2.);
        assert_eq!(columns_at(-2), 0);
        assert_eq!(columns_at(1), 3);
    }

    /// A pinch steps once it has gone an eighth, then a quarter for each step after; the wheel a
    /// level a notch, a touchpad's turns gathered.
    #[test]
    fn a_pinch_and_the_wheel_step_as_the_phone_pinches() {
        let mut pinch = Pinch::start(1.);
        assert_eq!(pinch.update(0.95, 1), None);
        assert_eq!(pinch.update(0.89, 1), Some(2));
        assert_eq!(pinch.update(0.89 / 1.2, 2), None);
        assert_eq!(pinch.update(0.89 / 1.25, 2), Some(3));
        assert_eq!(pinch.update(0.89 / 1.25 * 1.25, 3), Some(2));
        // Past the list, the list made larger, as far as its largest.
        let mut pinch = Pinch::start(1.);
        assert_eq!(pinch.update(1.2, 0), Some(-1));
        assert_eq!(pinch.update(1.2 * 1.3, -1), Some(-2));
        assert_eq!(pinch.update(1.2 * 1.3 * 1.3, -2), Some(-3));
        assert_eq!(pinch.update(1.2 * 1.3 * 1.3 * 1.3, -3), None, "the largest list is the least there is");
        assert_eq!(pinch.update(1.2 * 1.3, -3), Some(-2));
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(-1.), 1);
        assert_eq!(wheel.turn(0.4), 0);
        assert_eq!(wheel.turn(0.7), -1);
        assert_eq!(stepped(5, 1), 5);
        assert_eq!(stepped(0, -1), -1);
        assert_eq!(stepped(-3, -1), -3);
        assert_eq!(stepped(-1, 3), 2);
    }

    /// The entry under a point is brought to the same point at another level, headings or none,
    /// and a point on a heading finds the row under it.
    #[test]
    fn brings_the_entry_under_the_fingers_to_them() {
        let list = Laid::list(500, 80., 68.);
        let places: Vec<usize> = (0..500).collect();
        let (rows, row_of) = wall_rows(&places, 8, None, None);
        let wall = Laid::of(&rows, &row_of, 80., 50., 34.);
        let entry = list.entry_at(10_000., 300., 0);
        assert_eq!(entry, (10_000. + 300. - 80.) as usize / 68);
        let offset = wall.bring(entry, 300.);
        assert_eq!(wall.entry_at(offset, 300., entry % 8), entry);
        assert_eq!(wall.bring(0, 600.), 0., "never above the top");
        let section = |at: &usize| (at / 10).to_string();
        let (rows, row_of) = wall_rows(&places, 3, Some(&section), None);
        let headed = Laid::of(&rows, &row_of, 80., 50., 34.);
        assert!(headed.is_head(0));
        assert_eq!(headed.entry_at(0., 81., 1), 1, "past the heading");
        // At a height bring need not stop short of for the first rows (it stops at the top).
        for entry in [0, 9, 10, 237, 499] {
            let offset = headed.bring(entry, 120.);
            assert_eq!(headed.entry_at(offset, 120., entry % 10 % 3), entry, "{entry}");
        }
        assert_eq!(headed.rows_between(80., 80. + 34. + 50.), (0, 2));
    }
}

//! The cards of ReportCards.tsx, laid out as React Native laid them: the opening, the charts (the
//! songs as a poster of their leader, the artists on podiums, the sounds in the golden
//! rectangle), the hours as a record, the figures, the last card and the tapes. Each body is
//! given the room between the card's top and its signature (`room`); every length is the phone's,
//! in the card's units.

use skia_safe::{BlendMode, Canvas, Color, ColorFilter, Image, Paint, Path, Point, Rect, color_filters};

use super::ground::fade_down;
use super::paint::{self, black, colour, cover_or_empty, fill, picture_in, round, rounded, white};
use super::text::{self, Laid, Style};
use super::{PAD, PAPER, SOFT, Sheet, WHITE, accent_on, field_of, ink_on, spiral};
use crate::recap::colour::{mix, with_alpha};
use crate::recap::report::{Body, Card, RANKED, RankedEntry, minutes_in, wall_rows};
use crate::recap::tapes::{Status, TapeLine};
use crate::recap::words::words;
use crate::stats::period::{format_duration, format_hour};
use crate::words::format::upper;

/// Where an item stands across its column.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Start,
    Centre,
}

/// One thing in a column: the room above it, its size, and how it draws itself at a place.
pub struct Item<'a> {
    pub top: f32,
    pub w: f32,
    pub h: f32,
    pub place: Place,
    pub draw: Box<dyn Fn(f32, f32) + 'a>,
}

/// Things one under another, as a View's children are laid in a column.
#[derive(Default)]
pub struct Column<'a> {
    pub items: Vec<Item<'a>>,
}

impl<'a> Column<'a> {
    /// Writing laid in the column's width (or narrower), [top] above it.
    pub fn text(&mut self, canvas: &'a Canvas, laid: Laid, top: f32) {
        let (w, h) = (laid.width, laid.height);
        self.items.push(Item { top, w, h, place: Place::Centre, draw: Box::new(move |x, y| laid.draw(canvas, x, y)) });
    }

    pub fn block(&mut self, top: f32, w: f32, h: f32, place: Place, draw: impl Fn(f32, f32) + 'a) {
        self.items.push(Item { top, w, h, place, draw: Box::new(draw) });
    }

    pub fn height(&self) -> f32 {
        self.items.iter().map(|item| item.top + item.h).sum()
    }

    /// Draws it from [y] down, in a column at [x] [width] wide.
    pub fn draw(&self, x: f32, mut y: f32, width: f32) {
        for item in &self.items {
            y += item.top;
            let left = if item.place == Place::Centre { x + (width - item.w) / 2.0 } else { x };
            (item.draw)(left, y);
            y += item.h;
        }
    }

    /// Draws it in the middle of [room], as `justifyContent: 'center'` does.
    pub fn draw_centred(&self, room: Rect) {
        self.draw(room.left, room.top + (room.height() - self.height()) / 2.0, room.width());
    }
}

/// The body of a card of ReportCards.tsx in [room]; [art_to] where the leader's picture or the
/// bright field ends, in units from the top of the room.
pub fn body(sheet: &Sheet, card: &Card, room: Rect, art_to: f32) {
    match &card.body {
        Body::Opening { seconds, change, comparison, .. } => opening(sheet, room, *seconds, *change, comparison),
        Body::Ranking { of: "artists", heading, entries, total, .. } => podium(sheet, room, heading, entries, *total),
        Body::Ranking { of: "genres", heading, entries, total, .. } => golden(sheet, room, heading, entries, *total),
        Body::Ranking { heading, entries, total, .. } => ranking(sheet, room, heading, entries, *total, art_to),
        Body::Clock { heading, hours, peak, daily, total, .. } => clock(sheet, room, card, heading, hours, *peak, *daily, *total),
        Body::Numbers { heading, items, wall } => numbers(sheet, room, heading, items, wall, art_to),
        Body::Closing { seconds, track, artist, track_seconds, artist_seconds, sample, artist_sample, .. } => {
            closing(sheet, room, *seconds, track.as_deref(), artist.as_deref(), (*track_seconds, *artist_seconds), (sample.as_deref(), artist_sample.as_deref()), art_to)
        }
        Body::Tapes { heading, lead, seconds, heard, finished, lines } => tapes(sheet, room, heading, lead, *seconds, *heard, *finished, lines),
        Body::Tape { heading, lead, line, rest, .. } => top_tape(sheet, room, heading, lead, line, rest),
        _ => {}
    }
}

/// The card's heading as the podium's, the sounds' and the hours' are: small spaced capitals in
/// the accent over the middle (CentredHeading).
pub fn centred_heading(sheet: &Sheet, heading: &str, accent: &str, width: f32) -> Laid {
    text::cut(&upper(heading), &sheet.style(11.0, 800.0, accent).spaced(2.5 * sheet.u).centred(), width, 1)
}

/// The leader's picture across the top of a chart's card, faded into the card's darkest colour
/// below and a little at the top for the address (LeaderArt).
pub fn leader_art(sheet: &Sheet, image: &Image, height: f32) {
    let rect = Rect::from_wh(sheet.w, height);
    picture_in(sheet.canvas, image, rect, &Path::rect(rect, None), true, 1.0);
    fade_down(sheet.canvas, Rect::from_ltrb(0.0, 0.0, sheet.w, height * 0.2), black(0.35), black(0.0), [0.0, 1.0]);
    let dark = colour(&sheet.stops[0]);
    fade_down(sheet.canvas, rect, dark.with_a(0), dark, [0.5, 1.0]);
}

/// The opening's wall: the covers at full strength without their colours and harder, the card's
/// middle colour multiplied in, its light one laid on thinly, and the card's colour over it as the
/// wall is set fainter (ToneWall).
pub fn tone_wall(sheet: &Sheet, ids: &[String]) {
    let known: Vec<&Image> = ids.iter().filter_map(|id| sheet.assets.covers.get(id)).collect();
    if known.is_empty() {
        return;
    }
    let canvas = sheet.canvas;
    let rows = wall_rows(f64::from(sheet.h / sheet.w));
    let (tile_w, tile_h) = (sheet.w / 3.0, sheet.h / rows as f32);
    // grayscale(1) then contrast(1.35), as CSS's filters are defined.
    let (r, g, b) = (0.2126 * 1.35, 0.7152 * 1.35, 0.0722 * 1.35);
    let shift = 0.5 - 0.5 * 1.35;
    let matrix = [r, g, b, 0.0, shift, r, g, b, 0.0, shift, r, g, b, 0.0, shift, 0.0, 0.0, 0.0, 1.0, 0.0];
    let filter: ColorFilter = color_filters::matrix_row_major(&matrix, None);
    let mut toned = Paint::default();
    toned.set_color_filter(filter);
    canvas.save_layer(&skia_safe::canvas::SaveLayerRec::default().paint(&toned));
    for row in 0..rows {
        for column in 0..3 {
            let image = known[(row * 3 + column) % known.len()];
            let rect = Rect::from_xywh(column as f32 * tile_w, row as f32 * tile_h, tile_w, tile_h);
            picture_in(canvas, image, rect, &Path::rect(rect, None), false, 1.0);
        }
    }
    canvas.restore();
    let whole = Rect::from_wh(sheet.w, sheet.h);
    let mut multiply = fill(colour(&sheet.stops[1]));
    multiply.set_blend_mode(BlendMode::Multiply);
    canvas.draw_rect(whole, &multiply);
    let mut screen = fill(colour(&with_alpha(&mix(&sheet.stops[2], "#ffffff", 0.4), 0.28)));
    screen.set_blend_mode(BlendMode::Screen);
    canvas.draw_rect(whole, &screen);
    // Strong is the wall as it is; normal and faint have the card's colour over it.
    let veil = (1.0 - sheet.look.wall / STRONG_WALL).max(0.0) * 0.75;
    if veil > 0.0 {
        canvas.draw_rect(whole, &fill(colour(&with_alpha(&sheet.stops[0], veil))));
    }
}

/// The wall's strength when it is set strongest: the toned wall at full.
const STRONG_WALL: f64 = 0.3;

/// The opening: a band of paper from edge to edge with the time on it in the poster type, and the
/// comparison with the period before as a slip under it where it is asked for.
fn opening(sheet: &Sheet, room: Rect, seconds: f64, change: Option<i64>, comparison: &str) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let ink = ink_on(&sheet.stops);
    let minutes = minutes_in(seconds);
    let inner = room.width();
    let label = |line: &str, size: f32| text::cut(&upper(line), &sheet.style(size, 800.0, &ink).spaced(2.6 * u), inner, 1);
    let top = label(&said.listened_for, 12.0);
    let figure = if sheet.look.hours { format_duration(seconds) } else { minutes.to_string() };
    let poster = text::fitted(&figure, &sheet.style(176.0, 400.0, &ink).poster().line(160.0 * u).spaced(-2.0 * u), inner, 1, false);
    let under = if sheet.look.hours {
        said.minutes(minutes)
    } else {
        format!("{} · {}", said.minutes_word(minutes), format_duration(seconds))
    };
    let foot = label(&under, 12.5);
    let band_h = 18.0 * u * 2.0 + top.height + poster.height + foot.height;
    let mut column = Column::default();
    column.block(0.0, sheet.w, band_h, Place::Start, move |_, y| {
        canvas.draw_rect(Rect::from_xywh(0.0, y, sheet.w, band_h), &fill(colour(PAPER)));
        let mut at = y + 18.0 * u;
        for laid in [&top, &poster, &foot] {
            laid.draw(canvas, sheet.pad, at);
            at += laid.height;
        }
    });
    if let Some(change) = change.filter(|_| sheet.look.compare) {
        let slip = text::cut(&said.change(change, comparison), &sheet.style(13.0, 800.0, &ink), inner, 1);
        let (w, h) = (slip.widest + 24.0 * u, slip.height + 12.0 * u);
        column.block(18.0 * u, w, h, Place::Centre, move |x, y| {
            canvas.save();
            canvas.rotate(-3.0, Some(Point::new(x + w / 2.0, y + h / 2.0)));
            canvas.draw_rect(Rect::from_xywh(x, y, w, h), &fill(colour(PAPER)));
            slip.draw(canvas, x + 12.0 * u, y + 6.0 * u);
            canvas.restore();
        });
    }
    // The band runs from edge to edge of the card, out of the body's margins.
    let y = room.top + (room.height() - column.height()) / 2.0;
    column.draw(0.0, y, sheet.w);
}

/// What a row did: who, and the time and the times as chosen.
fn did(sheet: &Sheet, entry: &RankedEntry) -> String {
    let said = words();
    [
        entry.detail.clone(),
        sheet.look.minutes.then(|| sheet.spoken(entry.seconds, false)),
        sheet.look.plays.then(|| said.plays(entry.plays)),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The time in all, small and under what the card says, where the recap is set to say it.
fn total<'a>(sheet: &'a Sheet, column: &mut Column<'a>, seconds: f64, width: f32) {
    if !sheet.look.totals || seconds <= 0.0 {
        return;
    }
    let line = words().total(&sheet.spoken(seconds, true));
    column.text(sheet.canvas, text::lay(&line, &sheet.style(13.0, 700.0, SOFT).centred(), Some(width)), 14.0 * sheet.u);
}

/// The room the time in all takes under a chart, where it is said.
const TOTAL_ROOM: f32 = 30.0;

/// The songs' chart: the leader, a great 1 beside its name over the foot of its picture, and the
/// rest in rows on stripes by turns, in and out, smaller where they would run past the foot.
fn ranking(sheet: &Sheet, room: Rect, heading: &str, entries: &[RankedEntry], seconds: f64, art_to: f32) {
    let u = sheet.u;
    let compact = sheet.look.rows > RANKED;
    let accent = accent_on(&sheet.stops);
    let spacer = (art_to - if compact { 52.0 } else { 64.0 }).max(0.0) * u;
    let leader = entries.first().map(|entry| leader(sheet, entry, heading, &accent, room.width()));
    let rows = |fit: f32| {
        let mut column = Column::default();
        for (index, entry) in entries.iter().skip(1).enumerate() {
            let band = if index % 2 == 0 { with_alpha(&accent, 0.1) } else { with_alpha(&accent, 0.03) };
            rank(sheet, &mut column, entry, u * fit, index % 2 == 1, &band, if index == 0 { (if compact { 8.0 } else { 14.0 }) * u * fit } else { 0.0 });
        }
        column
    };
    let mut after = Column::default();
    total(sheet, &mut after, seconds, room.width());
    // The rows drawn smaller where they would run past the foot, the leader as it is (useFitted).
    let whole = spacer + leader.as_ref().map_or(0.0, |l| l.height()) + rows(1.0).height() + after.height();
    let part = rows(1.0).height();
    let fit = if whole > room.height() && part > 0.0 { ((room.height() - (whole - part)) / part).clamp(0.5, 1.0) } else { 1.0 };
    let mut y = room.top + spacer;
    if let Some(leader) = &leader {
        leader.draw(room.left, y, room.width());
        y += leader.height();
    }
    let rows = rows(fit);
    rows.draw(room.left, y, room.width());
    after.draw(room.left, y + rows.height(), room.width());
}

/// The chart's winner: a great 1 in the poster type as tall as what is beside it, its top level
/// with the heading's capitals and its foot on the line the last words stand on (Leader).
fn leader<'a>(sheet: &'a Sheet, entry: &RankedEntry, heading: &str, accent: &str, width: f32) -> Column<'a> {
    let u = sheet.u;
    let canvas = sheet.canvas;
    let (cap, ascender, wide) = text::poster_figure("1");
    // Laid first at the room less a 1 of a likely size, then the 1 at the size they make.
    let guess = 8.0 * u + wide * 100.0 * u;
    let beside = |room: f32| {
        let head = text::cut(&upper(heading), &sheet.style(10.0, 800.0, accent).spaced(2.0 * u), room, 1);
        let name = text::fitted(&entry.label, &sheet.style(20.0, 800.0, WHITE).line(23.0 * u), room, 2, true);
        let line = did(sheet, entry);
        let detail = (!line.is_empty()).then(|| text::cut(&line, &sheet.style(12.0, 400.0, SOFT), room, 1));
        (head, name, detail)
    };
    let (head, name, detail) = beside(width - guess);
    let name_top = head.height + sheet.pt(3.0);
    let detail_top = name_top + name.height + 2.0 * u;
    let last_base = match &detail {
        Some(detail) => detail_top + detail.last_baseline,
        None => name_top + name.last_baseline,
    };
    let size = (last_base - head.cap_top) / cap;
    let one_w = wide * size + 8.0 * u;
    let (head, name, detail) = beside(width - one_w);
    let height = detail_top + detail.as_ref().map_or(0.0, |d| d.height);
    let figure = text::lay("1", &Style::new(size, 400.0, paint::ink(accent)).poster(), None);
    let mut column = Column::default();
    column.block(0.0, width, height, Place::Start, move |x, y| {
        // Its capitals' top where the heading's are: its own top that far over them.
        figure.draw(canvas, x, y + head.cap_top - (ascender - cap) * size);
        let left = x + one_w;
        head.draw(canvas, left, y);
        name.draw(canvas, left, y + name_top);
        if let Some(detail) = &detail {
            detail.draw(canvas, left, y + detail_top);
        }
    });
    column
}

/// One under the leader: no number, its cover, its name and what it did, on a stripe across the
/// whole card, set in from the left or the right by turns (Rank).
#[allow(clippy::too_many_arguments)]
fn rank<'a>(sheet: &'a Sheet, column: &mut Column<'a>, entry: &RankedEntry, u: f32, shifted: bool, band: &str, top: f32) {
    let compact = sheet.look.rows > RANKED;
    let inset = if compact { 20.0 } else { 30.0 } * u;
    let side = PAD * sheet.u;
    let gap = if compact { 9.0 } else { 12.0 } * u;
    let size = if compact { 30.0 } else { 46.0 } * u;
    let vertical = if compact { 3.0 } else { 6.0 } * u;
    let left = side + if shifted { inset } else { 0.0 };
    let right = side + if shifted { 0.0 } else { inset };
    let text_w = sheet.w - left - right - size - gap;
    let label = text::fitted(&entry.label, &Style::new(if compact { 12.5 } else { 14.5 } * u, 600.0, paint::ink(WHITE)), text_w, 1, false);
    let line = did(sheet, entry);
    let detail = (!line.is_empty()).then(|| text::cut(&line, &Style::new(if compact { 10.0 } else { 11.5 } * u, 400.0, paint::ink(SOFT)), text_w, 1));
    let words_h = label.height + detail.as_ref().map_or(0.0, |d| d.height + sheet.pt(1.0));
    let height = size.max(words_h) + 2.0 * vertical;
    let image = sheet.cover(entry.sample.as_deref()).cloned();
    let (canvas, band, w, hair) = (sheet.canvas, colour(band), sheet.w, sheet.pt(0.4));
    column.block(top, w, height, Place::Start, move |_, y| {
        canvas.draw_rect(Rect::from_xywh(0.0, y, w, height), &fill(band));
        let cover = Rect::from_xywh(left, y + (height - size) / 2.0, size, size);
        cover_or_empty(canvas, image.as_ref(), cover, size * 0.16, hair);
        let x = left + size + gap;
        let mut at = y + (height - words_h) / 2.0;
        label.draw(canvas, x, at);
        at += label.height + sheet.pt(1.0);
        if let Some(detail) = &detail {
            detail.draw(canvas, x, at);
        }
    });
}

/// Each place's photograph, step, name and how wide its column is against the others.
#[derive(Clone, Copy)]
struct Step {
    photo: f32,
    step: f32,
    name: f32,
    share: f32,
}

fn step_of(place: usize) -> Step {
    match place {
        1 => Step { photo: 132.0, step: 70.0, name: 16.0, share: 1.5 },
        2 => Step { photo: 86.0, step: 44.0, name: 13.5, share: 1.0 },
        3 => Step { photo: 78.0, step: 30.0, name: 13.5, share: 1.0 },
        4 => Step { photo: 68.0, step: 26.0, name: 12.5, share: 1.0 },
        5 => Step { photo: 64.0, step: 18.0, name: 12.5, share: 1.0 },
        _ => Step { photo: 50.0, step: [24.0, 20.0, 16.0, 12.0, 9.0][(place - 6).min(4)], name: 10.5, share: 1.0 },
    }
}

/// The artists on podiums: the first three on theirs, the first in the middle and highest; the
/// fourth and fifth on a smaller one under it, and with ten the rest on a smaller one still.
fn podium(sheet: &Sheet, room: Rect, heading: &str, entries: &[RankedEntry], seconds: f64) {
    let u = sheet.u;
    let compact = sheet.look.rows > RANKED;
    let accent = accent_on(&sheet.stops);
    let heading = centred_heading(sheet, heading, &accent, room.width());
    let tiers = |scale: f32| {
        let mut column = Column::default();
        let mut tier = |places: &[usize], gap: f32, top: f32, narrow: f32| {
            let steps: Vec<(usize, &RankedEntry)> = places.iter().filter_map(|&place| entries.get(place - 1).map(|entry| (place, entry))).collect();
            if steps.is_empty() {
                return;
            }
            let width = room.width() * narrow;
            let shares: f32 = steps.iter().map(|(place, _)| step_of(*place).share).sum();
            let free = width - gap * (steps.len() - 1) as f32;
            let drawn: Vec<(f32, Column)> = steps.iter().map(|(place, entry)| {
                let w = free * step_of(*place).share / shares;
                (w, podium_step(sheet, entry, *place, u * scale, w, &accent))
            }).collect();
            let height = drawn.iter().map(|(_, c)| c.height()).fold(0.0, f32::max);
            column.block(top, width, height, Place::Centre, move |x, y| {
                let mut at = x;
                for (w, step) in &drawn {
                    // Standing on the row's foot.
                    step.draw(at, y + height - step.height(), *w);
                    at += w + gap;
                }
            });
        };
        tier(&[2, 1, 3], 6.0 * u, 20.0 * u, 1.0);
        if entries.len() > 3 {
            tier(&[4, 5], 10.0 * u, 14.0 * u, 0.76);
        }
        if compact && entries.len() > 5 {
            tier(&[6, 7, 8, 9, 10], 4.0 * u, 12.0 * u, 1.0);
        }
        column
    };
    let base = if compact { 0.86 } else { 1.0 };
    let mut after = Column::default();
    total(sheet, &mut after, seconds, room.width());
    let part = tiers(base).height();
    let whole = heading.height - 12.0 * u + part + after.height();
    let fit = if whole > room.height() && part > 0.0 { ((room.height() - (whole - part)) / part).clamp(0.5, 1.0) } else { 1.0 };
    let tiers = tiers(base * fit);
    let mut column = Column::default();
    column.text(sheet.canvas, heading, -12.0 * u);
    column.items.extend(tiers.items);
    column.items.extend(after.items);
    column.draw_centred(room);
}

/// One step of a podium: the photograph in a ring, the name, what it did, the step with its place.
fn podium_step<'a>(sheet: &'a Sheet, entry: &RankedEntry, place: usize, u: f32, width: f32, accent: &str) -> Column<'a> {
    let canvas = sheet.canvas;
    let size = step_of(place);
    let photo = size.photo * u;
    let mut column = Column::default();
    // A podium is of artists: each by their photograph where there is one.
    let image = sheet.artist(Some(&entry.key), entry.sample.as_deref()).cloned();
    let ring = colour(accent);
    let border = (1.5f32).max(size.photo * 0.03) * u;
    column.block(0.0, photo, photo, Place::Centre, move |x, y| {
        let (cx, cy, r) = (x + photo / 2.0, y + photo / 2.0, photo / 2.0);
        match &image {
            Some(image) => picture_in(canvas, image, Rect::from_xywh(x, y, photo, photo), &round(cx, cy, r), true, 1.0),
            None => {
                canvas.draw_circle((cx, cy), r, &fill(white(0.12)));
            }
        }
        canvas.draw_circle((cx, cy), r - border / 2.0, &paint::stroke(ring, border));
    });
    let name = text::fitted(&entry.label, &Style::new(size.name * u, 800.0, paint::ink(WHITE)).line(size.name * 1.2 * u).centred(), width, if place > 5 { 1 } else { 2 }, true);
    column.text(canvas, name, 4.0 * u);
    let line = did(sheet, entry);
    if !line.is_empty() && place <= 5 {
        column.text(canvas, text::cut(&line, &Style::new((size.name - 1.0) * u, 400.0, paint::ink(SOFT)).centred(), width, 1), 0.0);
    }
    let step_h = size.step * u;
    let fill_colour = if place == 1 { accent.to_string() } else { mix(accent, &sheet.stops[1], (0.12 + place as f32 * 0.06).min(0.6) as f64) };
    let figure = text::lay(
        &place.to_string(),
        &Style::new((size.step * 0.62).min(40.0) * u, 400.0, paint::ink(&sheet.stops[0])).poster().line((size.step * 0.8).min(46.0) * u),
        None,
    );
    let corner = 5.0 * u;
    column.block(4.0 * u, width, step_h, Place::Start, move |x, y| {
        let rect = Rect::from_xywh(x, y, width, step_h);
        let rrect = skia_safe::RRect::new_rect_radii(rect, &[Point::new(corner, corner), Point::new(corner, corner), Point::new(0.0, 0.0), Point::new(0.0, 0.0)]);
        canvas.draw_rrect(rrect, &fill(colour(&fill_colour)));
        canvas.save();
        canvas.clip_rect(rect, None, true);
        figure.draw(canvas, x + (width - figure.widest) / 2.0, y);
        canvas.restore();
    });
    column
}

/// One square of the golden rectangle: where it is, and how large.
struct Square {
    x: f32,
    y: f32,
    size: f32,
}

/// [count] squares cut from the largest upright golden rectangle in [width] by [height]: from its
/// top, its right, its foot, its left, and round again (goldenTiles); and the rectangle's size.
fn golden_tiles(width: f32, height: f32, count: usize) -> (Vec<Square>, f32, f32) {
    let phi = (1.0 + 5f32.sqrt()) / 2.0;
    let mut w = width.min(height / phi);
    let mut h = w * phi;
    let frame = (w, h);
    let (mut x, mut y) = (0.0, 0.0);
    let mut out = Vec::new();
    for at in 0..count {
        match at % 4 {
            0 => {
                out.push(Square { x, y, size: w });
                y += w;
                h -= w;
            }
            1 => {
                out.push(Square { x: x + w - h, y, size: h });
                w -= h;
            }
            2 => {
                out.push(Square { x, y: y + h - w, size: w });
                h -= w;
            }
            _ => {
                out.push(Square { x, y, size: h });
                x += h;
                w -= h;
            }
        }
    }
    (out, frame.0, frame.1)
}

/// How many quarters the golden spiral turns, and the room round the rectangle for its glow.
const SPIRAL_TURNS: usize = 14;
const SPIRAL_ROOM: f32 = 8.0;

/// The sounds in the golden rectangle: the first the largest square, each after it the last's
/// 1/φ, the golden spiral drawn through them all, the names and times over it (Golden).
fn golden(sheet: &Sheet, room: Rect, heading: &str, entries: &[RankedEntry], seconds: f64) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let accent = accent_on(&sheet.stops);
    let heading = centred_heading(sheet, heading, &accent, room.width());
    let top = room.top - 12.0 * u;
    heading.draw(canvas, room.left, top);
    let area = Rect::from_ltrb(room.left, top + heading.height + 10.0 * u, room.right, room.bottom);
    let totals = if sheet.look.totals { TOTAL_ROOM * u } else { 0.0 };
    let (tiles, frame_w, frame_h) = golden_tiles(area.width(), area.height() - totals, entries.len());
    let mut after = Column::default();
    total(sheet, &mut after, seconds, area.width());
    let group = frame_h + after.height();
    let (fx, fy) = (area.left + (area.width() - frame_w) / 2.0, area.top + (area.height() - group) / 2.0);
    canvas.draw_rect(Rect::from_xywh(fx, fy, frame_w, frame_h), &fill(colour(&sheet.stops[0])));
    let field = field_of(&sheet.stops, &sheet.look.accent);
    let line = colour(&sheet.stops[0]);
    for (index, (tile, entry)) in tiles.iter().zip(entries).enumerate() {
        let rect = Rect::from_xywh(fx + tile.x, fy + tile.y, tile.size, tile.size);
        canvas.save();
        canvas.clip_rect(rect, None, true);
        canvas.draw_rect(rect, &fill(colour(&mix(&field, &sheet.stops[0], index as f64 / tiles.len().max(1) as f64))));
        if let Some(image) = sheet.cover(entry.sample.as_deref()) {
            picture_in(canvas, image, rect, &Path::rect(rect, None), false, 1.0);
        }
        if tile.size >= 40.0 * u {
            fade_down(canvas, rect, line.with_a(0), line.with_a(191), [0.45, 1.0]);
        }
        canvas.restore();
        let border = 1.5 * u;
        canvas.draw_rect(rect.with_inset((border / 2.0, border / 2.0)), &paint::stroke(line, border));
    }
    let room_glow = SPIRAL_ROOM * u;
    spiral::draw(
        canvas,
        fx - room_glow,
        fy - room_glow,
        frame_w + room_glow * 2.0,
        frame_h + room_glow * 2.0,
        SPIRAL_TURNS,
        room_glow,
        2.6 * u,
        Color::from_rgb(0xf2, 0xb6, 0x32),
        Color::from_argb(0xa0, 0xff, 0xc4, 0x40),
        Color::from_rgb(0xff, 0xf4, 0xc2),
    );
    // The names and the times over the spiral, which runs under them.
    for (tile, entry) in tiles.iter().zip(entries) {
        let size = tile.size;
        let named = size >= 40.0 * u;
        let timed = size >= 58.0 * u && sheet.look.minutes;
        let inner = 1.5 * u + (4.0 * u).max(size * 0.07);
        let width = size - inner * 2.0;
        let mut column = Column::default();
        if named {
            column.text(canvas, text::fitted(&upper(&entry.label), &Style::new(size * 0.17, 400.0, paint::ink(WHITE)).poster().line(size * 0.18), width, 1, false), 0.0);
        }
        if timed {
            column.text(canvas, text::cut(&sheet.spoken(entry.seconds, false), &Style::new((8.0 * u).max(size * 0.07), 800.0, paint::ink(WHITE)), width, 1), 0.0);
        }
        let (x, y) = (fx + tile.x + inner, fy + tile.y + size - inner - column.height());
        column.draw(x, y, width);
    }
    after.draw(area.left, fy + frame_h, area.width());
}

/// The day as a record: a dark disc and its grooves, the hours as spokes round the cover in the
/// middle, the busiest in the accent, and that hour under it large (Clock).
#[allow(clippy::too_many_arguments)]
fn clock(sheet: &Sheet, room: Rect, card: &Card, heading: &str, hours: &[f64], peak: Option<usize>, daily: Option<f64>, seconds: f64) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let accent = accent_on(&sheet.stops);
    let heading = centred_heading(sheet, heading, &accent, room.width());
    let heading_h = heading.height;
    heading.draw(canvas, room.left, room.top);
    let under = Rect::from_ltrb(room.left, room.top + heading_h, room.right, room.bottom);
    let most = hours.iter().copied().fold(1.0, f64::max);
    let box_side = 300.0 * u;
    let (face, inner, reach, label_at, thick) = (46.0 * u, 62.0 * u, 66.0 * u, 141.0 * u, 8.0 * u);
    let disc = label_at - 12.0 * u;
    let art = sheet.cover(card.tint.as_deref()).cloned();
    let hours = hours.to_vec();
    let accent_c = colour(&accent);
    let mark_style = sheet.style(10.5, 400.0, SOFT).line(15.0 * u).centred();
    let mut column = Column::default();
    let pt = sheet.pt(0.5);
    column.block(0.0, box_side, box_side, Place::Centre, move |x, y| {
        let (cx, cy) = (x + box_side / 2.0, y + box_side / 2.0);
        canvas.draw_circle((cx, cy), disc, &fill(black(0.3)));
        let grooves = ((disc - face - 8.0 * u) / (9.0 * u)).floor().max(0.0) as usize;
        let groove = paint::stroke(white(0.1), pt.max(0.6 * u));
        for at in 0..grooves {
            canvas.draw_circle((cx, cy), face + 8.0 * u + at as f32 * 9.0 * u, &groove);
        }
        for (hour, &heard) in hours.iter().enumerate() {
            // A stub for an empty hour, so the ring stays a ring.
            let length = (4.0 * u).max((heard / most) as f32 * reach);
            canvas.save();
            canvas.rotate(hour as f32 * 15.0, Some(Point::new(cx, cy)));
            let spoke = Rect::from_xywh(cx - thick / 2.0, cy - inner - length, thick, length);
            let tone = if Some(hour) == peak { accent_c } else { white(0.5) };
            canvas.draw_rrect(skia_safe::RRect::new_rect_xy(spoke, thick / 2.0, thick / 2.0), &fill(tone));
            canvas.restore();
        }
        if let Some(art) = &art {
            canvas.draw_circle((cx, cy), face, &fill(white(0.14)));
            picture_in(canvas, art, Rect::from_xywh(cx - face, cy - face, face * 2.0, face * 2.0), &round(cx, cy, face), false, 1.0);
        }
        for hour in [0usize, 6, 12, 18] {
            let mark = text::lay(&format_hour(hour), &mark_style, Some(46.0 * u));
            let angle = (hour as f32 * 15.0).to_radians();
            let (mx, my) = (cx + angle.sin() * label_at, cy - angle.cos() * label_at);
            mark.draw(canvas, mx - 23.0 * u, my - mark.height / 2.0);
        }
    });
    if let Some(peak) = peak {
        column.text(canvas, text::lay(&format_hour(peak), &sheet.style(66.0, 400.0, &accent).poster().line(64.0 * u).centred(), Some(under.width())), 6.0 * u);
        let label = upper(&crate::stats::words::words().figures.peak_hour);
        column.text(canvas, text::cut(&label, &sheet.style(11.0, 800.0, SOFT).spaced(2.4 * u).centred(), under.width(), 1), 4.0 * u);
    }
    if let Some(daily) = daily.filter(|_| sheet.look.daily) {
        let line = words().per_day(&sheet.spoken(daily, true));
        column.text(canvas, text::lay(&line, &sheet.style(14.0, 500.0, SOFT).centred(), Some(under.width())), 10.0 * u);
    }
    total(sheet, &mut column, seconds, under.width());
    column.draw_centred(under);
}

/// The albums in the figures' strip, and their size.
const STRIP: usize = 5;
const STRIP_SIZE: f32 = 64.0;

/// The figures: the first, the time, in the poster type across the bright field in the card's
/// darkest colour; the period's albums in a strip where the colours meet; the rest under it on the
/// dark, two to a row, in the field's colour (Numbers).
fn numbers(sheet: &Sheet, room: Rect, heading: &str, items: &[crate::recap::report::Item], wall: &[String], edge: f32) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let ink = sheet.stops[0].clone();
    let field = field_of(&sheet.stops, &sheet.look.accent);
    let strip: Vec<&Image> = wall.iter().filter_map(|id| sheet.assets.covers.get(id)).take(STRIP).collect();
    let half = if strip.is_empty() { 0.0 } else { STRIP_SIZE / 2.0 };
    let width = room.width();
    // On the field, from its foot up.
    let mut on_field = Column::default();
    on_field.text(canvas, text::cut(&upper(heading), &sheet.style(12.0, 800.0, &ink).spaced(2.6 * u), width, 1), 0.0);
    if let Some(first) = items.first() {
        on_field.text(canvas, text::fitted(&first.value, &sheet.style(136.0, 400.0, &ink).poster().line(126.0 * u).spaced(-2.0 * u), width, 1, false), 0.0);
        on_field.text(canvas, text::lay(&upper(&first.label), &sheet.style(12.5, 800.0, &ink).spaced(2.6 * u), Some(width)), 0.0);
    }
    let field_foot = room.top + edge * u - (16.0 + half) * u;
    on_field.draw(room.left, field_foot - on_field.height(), width);
    // The rest, two to a row, under the strip.
    let mut y = room.top + edge * u + (22.0 + half) * u;
    let half_w = width / 2.0;
    for pair in items[1.min(items.len())..].chunks(2) {
        let mut tallest: f32 = 0.0;
        for (column, item) in pair.iter().enumerate() {
            let inner = half_w - sheet.pt(8.0);
            let value = text::fitted(&item.value, &sheet.style(34.0, 400.0, &field).poster().line(36.0 * u), inner, 1, false);
            let label = text::lay(&upper(&item.label), &sheet.style(10.0, 800.0, SOFT).spaced(1.8 * u), Some(inner));
            let x = room.left + column as f32 * half_w;
            value.draw(canvas, x, y);
            label.draw(canvas, x, y + value.height);
            tallest = tallest.max(value.height + label.height);
        }
        y += tallest + 14.0 * u;
    }
    if !strip.is_empty() {
        let size = STRIP_SIZE * u;
        let gap = 6.0 * u;
        let across = strip.len() as f32 * size + (strip.len() - 1) as f32 * gap;
        let (x0, y0) = ((sheet.w - across) / 2.0, room.top + (edge - half) * u);
        canvas.save();
        canvas.rotate(-4.0, Some(Point::new(sheet.w / 2.0, y0 + size / 2.0)));
        for (at, image) in strip.iter().enumerate() {
            let rect = Rect::from_xywh(x0 + at as f32 * (size + gap), y0, size, size);
            picture_in(canvas, image, rect, &rounded(rect, 6.0 * u), false, 1.0);
            let border = 2.0 * u;
            canvas.draw_path(&rounded(rect.with_inset((border / 2.0, border / 2.0)), 6.0 * u - border / 2.0), &paint::stroke(colour(&field), border));
        }
        canvas.restore();
    }
}

/// The last card's cover, the artist's round picture under it, and how far the cover stands up
/// into the bright field.
const CLOSING_COVER: f32 = 144.0;
const CLOSING_ROUND: f32 = 112.0;
const CLOSING_OVER: f32 = 46.0;

/// The last card: the whole time in the poster type on the bright field; the period's song's cover
/// over where the colours meet and its artist round under it; the two named beside them (Closing).
#[allow(clippy::too_many_arguments)]
fn closing(
    sheet: &Sheet,
    room: Rect,
    seconds: f64,
    track: Option<&str>,
    artist: Option<&str>,
    (track_seconds, artist_seconds): (f64, f64),
    (sample, artist_sample): (Option<&str>, Option<&str>),
    edge: f32,
) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let ink = sheet.stops[0].clone();
    let field = field_of(&sheet.stops, &sheet.look.accent);
    let art = sheet.cover(sample);
    // A photograph makes the round a picture of somebody rather than a second record, and brings
    // back the pair where the artist's best song was the period's (no `artist_sample`).
    let second = sheet.artist(artist, artist_sample);
    let width = room.width();
    let minutes = minutes_in(seconds);
    let mut on_field = Column::default();
    let figure = if sheet.look.hours { format_duration(seconds) } else { minutes.to_string() };
    on_field.text(canvas, text::fitted(&figure, &sheet.style(140.0, 400.0, &ink).poster().line(128.0 * u).spaced(-2.0 * u), width, 1, false), 0.0);
    let under = if sheet.look.hours { said.minutes(minutes) } else { format!("{} · {}", said.minutes_word(minutes), format_duration(seconds)) };
    on_field.text(canvas, text::lay(&upper(&under), &sheet.style(12.5, 800.0, &ink).spaced(2.6 * u), Some(width)), 0.0);
    let foot = room.top + edge * u - (if art.is_some() { CLOSING_OVER + 14.0 } else { 16.0 }) * u;
    on_field.draw(room.left, foot - on_field.height(), width);

    let big = CLOSING_COVER * u;
    let round_size = CLOSING_ROUND * u;
    let cover_top = room.top + edge * u - CLOSING_OVER * u;
    if let Some(art) = art {
        let rect = Rect::from_xywh(room.right - big, cover_top, big, big);
        let shape = rounded(rect, 14.0 * u);
        canvas.draw_path(&shape, &fill(white(0.12)));
        picture_in(canvas, art, rect, &shape, false, 1.0);
    }
    if let Some(second) = second {
        let top = cover_top + big - 18.0 * u;
        let left = room.right - (big - round_size) / 2.0 - round_size;
        let (cx, cy, r) = (left + round_size / 2.0, top + round_size / 2.0, round_size / 2.0);
        canvas.draw_circle((cx, cy), r, &fill(white(0.12)));
        picture_in(canvas, second, Rect::from_xywh(left, top, round_size, round_size), &round(cx, cy, r), false, 1.0);
        let border = 3.0 * u;
        canvas.draw_circle((cx, cy), r - border / 2.0, &paint::stroke(colour(&field), border));
    }
    // The two names one under the other beside the pictures.
    let beside = width - big - 14.0 * u;
    let mut names = Column::default();
    let mut named = |label: &str, value: &str, note: String, top: f32| {
        names.text(canvas, text::lay(&upper(label), &sheet.style(11.5, 700.0, &field).spaced(2.0 * u), Some(beside)), top);
        names.text(canvas, text::fitted(value, &sheet.style(24.0, 700.0, WHITE), beside, 2, true), sheet.pt(4.0));
        names.text(canvas, text::lay(&note, &sheet.style(14.0, 600.0, SOFT), Some(beside)), 2.0 * u);
    };
    if let Some(track) = track {
        named(&said.most_played, track, sheet.spoken(track_seconds, true), 0.0);
    }
    if let Some(artist) = artist {
        named(&said.most_played_artist, artist, sheet.spoken(artist_seconds, true), if track.is_some() { 20.0 * u } else { 0.0 });
    }
    for item in &mut names.items {
        item.place = Place::Start;
    }
    names.draw(room.left, room.top + edge * u + 14.0 * u, beside);
}

/// A tape's picture: the cover of a part of it (a show's own picture is not read here yet).
fn tape_art<'a>(sheet: &'a Sheet, line: &TapeLine) -> Option<&'a Image> {
    sheet.cover(Some(&line.sample))
}

/// Where a tape had got to, in words.
fn status_of(status: &Option<Status>) -> Option<String> {
    let said = words();
    match status.as_ref()? {
        Status::Finished => Some(said.tape_finished.clone()),
        Status::Episodes { count } => Some(said.episodes(*count as i64)),
        Status::Progress { share } => Some(said.progress_in(&crate::words::format::percent(crate::stats::clock::js_round(share * 100.0)))),
    }
}

/// A card's heading as a paragraph's: large and white, the lead under it (Heading).
fn heading<'a>(sheet: &'a Sheet, heading: &str, lead: &str, width: f32) -> Column<'a> {
    let u = sheet.u;
    let mut column = Column::default();
    let head = text::lay(heading, &sheet.style(27.0, 800.0, WHITE).line(32.0 * u), Some(width));
    column.text(sheet.canvas, head, 0.0);
    if !lead.is_empty() {
        column.text(sheet.canvas, text::lay(lead, &sheet.style(14.0, 500.0, SOFT).centred(), Some(width)), 4.0 * u);
    }
    for item in &mut column.items {
        item.place = Place::Start;
    }
    column
}

/// The period's tapes as a list: the time they took, how many and how many finished, and the
/// three listened to longest with their time and where each had got to (Tapes).
#[allow(clippy::too_many_arguments)]
fn tapes(sheet: &Sheet, room: Rect, title: &str, lead: &str, seconds: f64, heard: usize, finished: usize, lines: &[TapeLine]) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let width = room.width();
    let head = heading(sheet, title, lead, width);
    head.draw(room.left, room.top, width);
    let under = Rect::from_ltrb(room.left, room.top + head.height() + 16.0 * u, room.right, room.bottom);
    let mut column = Column::default();
    let figure = if sheet.look.hours { format_duration(seconds) } else { minutes_in(seconds).to_string() };
    column.text(canvas, text::lay(&figure, &sheet.style(52.0, 800.0, WHITE).line(60.0 * u).centred(), Some(width)), 0.0);
    if !sheet.look.hours {
        column.text(canvas, text::lay(&said.minutes_word(minutes_in(seconds)), &sheet.style(18.0, 700.0, WHITE).line(24.0 * u).centred(), Some(width)), 0.0);
    }
    column.text(canvas, text::lay(&said.tapes_count(heard as i64, finished as i64), &sheet.style(13.0, 500.0, SOFT).centred(), Some(width)), 6.0 * u);
    for (at, line) in lines.iter().enumerate() {
        let size = 40.0 * u;
        let time = text::lay(&sheet.spoken(line.seconds, false), &sheet.style(13.0, 700.0, WHITE), None);
        let status = status_of(&line.status).map(|status| text::lay(&status, &sheet.style(11.0, 600.0, SOFT), None));
        let counts_w = time.widest.max(status.as_ref().map_or(0.0, |s| s.widest));
        let words_w = width - size - 2.0 * 10.0 * u - counts_w;
        let name = text::cut(&line.name, &sheet.style(16.0, 600.0, WHITE), words_w, 1);
        let by = line.by.as_ref().map(|by| text::cut(by, &sheet.style(12.0, 400.0, SOFT), words_w, 1));
        let words_h = name.height + by.as_ref().map_or(0.0, |b| b.height);
        let counts_h = time.height + status.as_ref().map_or(0.0, |s| s.height + 2.0 * u);
        let height = size.max(words_h).max(counts_h);
        let image = tape_art(sheet, line).cloned();
        let hair = sheet.pt(0.4);
        column.block(if at == 0 { 26.0 * u } else { 12.0 * u }, width, height, Place::Start, move |x, y| {
            cover_or_empty(canvas, image.as_ref(), Rect::from_xywh(x, y + (height - size) / 2.0, size, size), size * 0.16, hair);
            let left = x + size + 10.0 * u;
            let mut at = y + (height - words_h) / 2.0;
            name.draw(canvas, left, at);
            at += name.height;
            if let Some(by) = &by {
                by.draw(canvas, left, at);
            }
            let right = x + width;
            let mut at = y + (height - counts_h) / 2.0;
            time.draw(canvas, right - time.widest, at);
            at += time.height + 2.0 * u;
            if let Some(status) = &status {
                status.draw(canvas, right - status.widest, at);
            }
        });
    }
    column.draw_centred(under);
}

/// The tape listened to longest, as itself: its picture large, its name, the time, where it had
/// got to, and the rest of the period's tapes named under it (TopTape).
fn top_tape(sheet: &Sheet, room: Rect, title: &str, lead: &str, line: &TapeLine, rest: &[String]) {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let width = room.width();
    let head = heading(sheet, title, lead, width);
    head.draw(room.left, room.top, width);
    let under = Rect::from_ltrb(room.left, room.top + head.height() + 16.0 * u, room.right, room.bottom);
    let mut column = Column::default();
    let big = 170.0 * u;
    let image = tape_art(sheet, line).cloned();
    let hair = sheet.pt(0.4);
    column.block(0.0, big, big, Place::Centre, move |x, y| cover_or_empty(canvas, image.as_ref(), Rect::from_xywh(x, y, big, big), 18.0 * u, hair));
    column.text(canvas, text::fitted(&line.name, &sheet.style(22.0, 700.0, WHITE).centred(), width, 2, true), 18.0 * u + sheet.pt(4.0));
    if let Some(by) = &line.by {
        column.text(canvas, text::lay(by, &sheet.style(13.5, 500.0, SOFT).centred(), Some(width)), 2.0 * u);
    }
    column.text(canvas, text::lay(&sheet.spoken(line.seconds, true), &sheet.style(34.0, 800.0, WHITE).line(40.0 * u).centred(), Some(width)), 14.0 * u);
    if let Some(status) = status_of(&line.status) {
        column.text(canvas, text::lay(&status, &sheet.style(13.0, 600.0, SOFT).centred(), Some(width)), 2.0 * u);
    }
    if !rest.is_empty() {
        let names = rest.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        column.text(canvas, text::cut(&said.and_more(&names), &sheet.style(12.5, 500.0, SOFT).centred(), width, 2), 16.0 * u);
    }
    column.draw_centred(under);
}

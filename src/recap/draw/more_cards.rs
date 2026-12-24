//! The recap's later cards, as the phone's MoreCards.tsx draws them: the first song as a polaroid,
//! the obsession, the new faces, the album, the months and the kind of listener. In the poster
//! style of the others: the heading small and spaced in the accent over the middle, large covers,
//! the figures in the poster type, the writing white.

use skia_safe::{Point, Rect};

use super::cards::{Column, Place, centred_heading};
use super::emblem::{Emblem, FRAME_H, FRAME_W};
use super::paint::{self, black, colour, cover_or_empty, fill, picture_in, round, white};
use super::text::{self, Style};
use super::{PAPER, SOFT, Sheet, WHITE, accent_on, ink_on};
use crate::recap::palette::listener_accent;
use crate::recap::report::{Body, Card, Colours};
use crate::recap::words::words;
use crate::words::format::upper;

/// The first song's picture, in the card's units, and the sizes of the other covers.
const POLAROID: f32 = 196.0;
const OBSESSION_COVER: f32 = 150.0;
const ALBUM_COVER: f32 = 206.0;
const REST_COVER: f32 = 50.0;
const MONTH_COVER: f32 = 60.0;
const STUCK_ROUND: f32 = 104.0;
/// How faint the column of a month still going is.
const GOING_FAINT: f32 = 0.55;
/// How tall the months' tallest column is.
const CHART_HEIGHT: f32 = 170.0;
/// How large the listener's picture is drawn against the card's units.
const EMBLEM_SCALE: f32 = 0.86;

/// The body of one of the later cards in [room]: its heading at the top, what it says in the
/// middle of the rest.
pub fn body(sheet: &Sheet, card: &Card, room: Rect) {
    let accent = match &card.body {
        // A kind of listener in its own accent with its own colours; the theme's with the theme's.
        Body::Listener { listener, .. } if !matches!(sheet.look.colours, Colours::Theme(_)) => {
            listener_accent(listener.kind).map_or_else(|| accent_on(&sheet.stops), str::to_string)
        }
        _ => accent_on(&sheet.stops),
    };
    let heading_text = match &card.body {
        Body::First { heading, .. }
        | Body::Obsession { heading, .. }
        | Body::NewFaces { heading, .. }
        | Body::Album { heading, .. }
        | Body::Months { heading, .. }
        | Body::Listener { heading, .. } => heading.as_str(),
        _ => return,
    };
    let head = centred_heading(sheet, heading_text, &accent, room.width());
    head.draw(sheet.canvas, room.left, room.top);
    let under = Rect::from_ltrb(room.left, room.top + head.height, room.right, room.bottom);
    let column = match &card.body {
        Body::First { first, .. } => first_song(sheet, first, under.width()),
        Body::Obsession { obsession, .. } => obsession_of(sheet, obsession, under.width(), &accent),
        Body::NewFaces { faces, .. } => new_faces(sheet, faces, under.width(), &accent),
        Body::Album { name, artist, seconds, sample, rest, .. } => album(sheet, name, artist.as_deref(), *seconds, sample, rest, under.width()),
        Body::Months { months, .. } => month_by_month(sheet, months, under.width(), &accent),
        Body::Listener { listener, .. } => {
            // From under the heading down, not centred: a long name rose over the heading.
            let column = listener_of(sheet, listener, under.width(), &accent);
            column.draw(under.left, under.top + 14.0 * sheet.u, under.width());
            return;
        }
        _ => return,
    };
    column.draw_centred(under);
}

/// A song's name large and its artist under it, centred, the name never cut (SongName).
fn song_name<'a>(sheet: &'a Sheet, column: &mut Column<'a>, title: &str, artist: Option<&str>, top: f32, width: f32) {
    let u = sheet.u;
    column.text(sheet.canvas, text::fitted(title, &sheet.style(22.0, 700.0, WHITE).centred(), width, 2, true), top * u + sheet.pt(4.0));
    if let Some(artist) = artist {
        column.text(sheet.canvas, text::cut(artist, &sheet.style(13.5, 500.0, SOFT).centred(), width, 1), 2.0 * u);
    }
}

/// A cover drawn large, square with soft corners, or an empty square where there is none.
fn big_cover<'a>(sheet: &'a Sheet, column: &mut Column<'a>, id: &str, size: f32, top: f32) {
    let side = size * sheet.u;
    let image = sheet.cover(Some(id)).cloned();
    let (canvas, corner, hair) = (sheet.canvas, 14.0 * sheet.u, sheet.pt(0.4));
    column.block(top, side, side, Place::Centre, move |x, y| cover_or_empty(canvas, image.as_ref(), Rect::from_xywh(x, y, side, side), corner, hair));
}

/// How the period began: its first song as a polaroid, a little turned, the day and the time it
/// was played written on its frame; its name under that, and the song it ended with (FirstSong).
fn first_song<'a>(sheet: &'a Sheet, first: &crate::recap::more::First, width: f32) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let ink = ink_on(&sheet.stops);
    let picture = POLAROID * u;
    let image = sheet.cover(Some(&first.song.id)).cloned();
    let when = crate::stats::clock::Calendar::here().fields(first.at);
    let written = crate::words::format::now_format().date_time(when.year, when.month as u32 + 1, when.day as u32, when.hour as u32, when.minute as u32);
    let date = text::cut(&written, &sheet.style(19.0, 400.0, &ink).poster().line(44.0 * u).spaced(0.6 * u).centred(), picture, 1);
    let (frame_w, frame_h) = (picture + 24.0 * u, 12.0 * u + picture + date.height);
    let mut column = Column::default();
    column.block(0.0, frame_w, frame_h, Place::Centre, move |x, y| {
        canvas.save();
        canvas.rotate(-4.0, Some(Point::new(x + frame_w / 2.0, y + frame_h / 2.0)));
        canvas.draw_rrect(skia_safe::RRect::new_rect_xy(Rect::from_xywh(x, y, frame_w, frame_h), 3.0 * u, 3.0 * u), &fill(colour(PAPER)));
        let rect = Rect::from_xywh(x + 12.0 * u, y + 12.0 * u, picture, picture);
        match &image {
            Some(image) => picture_in(canvas, image, rect, &skia_safe::Path::rect(rect, None), false, 1.0),
            None => {
                canvas.draw_rect(rect, &fill(black(0.12)));
            }
        }
        date.draw(canvas, x + 12.0 * u, y + 12.0 * u + picture);
        canvas.restore();
    });
    song_name(sheet, &mut column, &first.song.title, first.song.artist.as_deref(), 26.0, width);
    if let Some(last) = &first.last {
        let day = crate::stats::clock::Calendar::here().fields(last.at);
        let line = said.ended_with(&last.song.title, &said.date(day.month as usize, day.day));
        column.text(canvas, text::cut(&line, &sheet.style(12.5, 500.0, SOFT).centred(), width, 2), 16.0 * u);
    }
    column
}

/// The song played most in one day: its cover, how many times as a great figure, its name, and the
/// day said in two sentences (Obsession).
fn obsession_of<'a>(sheet: &'a Sheet, obsession: &crate::recap::more::Obsession, width: f32, accent: &str) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let mut column = Column::default();
    big_cover(sheet, &mut column, &obsession.song.id, OBSESSION_COVER, 0.0);
    column.text(canvas, text::lay(&format!("{}×", obsession.count), &sheet.style(116.0, 400.0, accent).poster().line(102.0 * u).centred(), Some(width)), 10.0 * u);
    song_name(sheet, &mut column, &obsession.song.title, obsession.song.artist.as_deref(), 6.0, width);
    let day = crate::stats::clock::Calendar::here().fields(obsession.day);
    let style = sheet.style(14.0, 700.0, WHITE).line(19.0 * u).centred();
    let line = said.obsession_line(&said.date(day.month as usize, day.day), obsession.count);
    column.text(canvas, text::fitted(&line, &style, width, 4, true), 14.0 * u);
    column.text(canvas, text::lay(&said.obsession_one_day, &style, Some(width)), 0.0);
    column
}

/// The artists heard for the first time: how many, as a great figure, and the one of them
/// listened to longest, round, with their time (NewFaces).
fn new_faces<'a>(sheet: &'a Sheet, faces: &crate::recap::more::NewFaces, width: f32, accent: &str) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let mut column = Column::default();
    column.text(canvas, text::fitted(&faces.count.to_string(), &sheet.style(150.0, 400.0, accent).poster().line(134.0 * u).spaced(-2.0 * u).centred(), width, 1, false), 0.0);
    let word = upper(&said.new_faces_word(faces.count as i64));
    column.text(canvas, text::fitted(&word, &sheet.style(12.5, 800.0, WHITE).line(17.0 * u).spaced(2.2 * u).centred(), width, 2, true), 0.0);
    if let Some(stuck) = &faces.stuck {
        column.text(canvas, text::cut(&upper(&said.stuck), &sheet.style(11.0, 800.0, accent).spaced(2.5 * u).centred(), width, 1), 34.0 * u);
        let side = STUCK_ROUND * u;
        let image = sheet.artist(Some(&stuck.name), stuck.sample.as_deref()).cloned();
        let ring = colour(accent);
        column.block(12.0 * u, side, side, Place::Centre, move |x, y| {
            let (cx, cy, r) = (x + side / 2.0, y + side / 2.0, side / 2.0);
            match &image {
                Some(image) => picture_in(canvas, image, Rect::from_xywh(x, y, side, side), &round(cx, cy, r), true, 1.0),
                None => {
                    canvas.draw_circle((cx, cy), r, &fill(white(0.12)));
                }
            }
            canvas.draw_circle((cx, cy), r - 1.5 * u, &paint::stroke(ring, 3.0 * u));
        });
        song_name(sheet, &mut column, &stuck.name, None, 10.0, width);
        column.text(canvas, text::lay(&sheet.spoken(stuck.seconds, true), &sheet.style(14.0, 600.0, SOFT).centred(), Some(width)), 2.0 * u);
    }
    column
}

/// The record listened to longest: its cover large, its name, who by and how long, and the next
/// ones small in a row under it (Album).
fn album<'a>(sheet: &'a Sheet, name: &str, artist: Option<&str>, seconds: f64, sample: &str, rest: &[crate::recap::more::AlbumAfter], width: f32) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let mut column = Column::default();
    big_cover(sheet, &mut column, sample, ALBUM_COVER, 0.0);
    column.text(canvas, text::fitted(name, &sheet.style(24.0, 700.0, WHITE).centred(), width, 2, true), 20.0 * u + sheet.pt(4.0));
    let said = [artist.map(str::to_string), Some(sheet.spoken(seconds, true))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    column.text(canvas, text::cut(&said, &sheet.style(13.5, 500.0, SOFT).centred(), width, 1), 2.0 * u);
    if !rest.is_empty() {
        let size = REST_COVER * u;
        let gap = 10.0 * u;
        let images: Vec<Option<skia_safe::Image>> = rest.iter().map(|album| sheet.cover(Some(&album.sample)).cloned()).collect();
        let across = images.len() as f32 * size + (images.len() - 1) as f32 * gap;
        let hair = sheet.pt(0.4);
        column.block(24.0 * u, across, size, Place::Centre, move |x, y| {
            for (at, image) in images.iter().enumerate() {
                cover_or_empty(canvas, image.as_ref(), Rect::from_xywh(x + at as f32 * (size + gap), y, size, size), size * 0.16, hair);
            }
        });
    }
    column
}

/// [text] that goes onto a second line only after its colon, every other space one that does not
/// break (breakingAfterColon).
fn breaking_after_colon(text: &str) -> String {
    let Some(at) = text.find([':', '：']) else { return text.to_string() };
    let colon = text[at..].chars().next().map_or(1, char::len_utf8);
    let keep = |part: &str| part.replace(' ', "\u{a0}");
    let rest = &text[at + colon..];
    let gap = if rest.starts_with(' ') { " " } else { "\u{200b}" };
    format!("{}{gap}{}", keep(&text[..at + colon]), keep(rest.trim_start()))
}

/// The year a month at a time: twelve columns of the time listened, the busiest in the accent,
/// the month still going fainter with three dots over it and those to come a dot; said under
/// them in words, and that month's song with its cover (MonthByMonth).
fn month_by_month<'a>(sheet: &'a Sheet, months: &crate::recap::more::Months, width: f32, accent: &str) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let most = months.months.iter().map(|m| m.seconds).fold(1.0, f64::max);
    let peak = &months.months[months.peak];
    let peak_month = crate::stats::clock::Calendar::here().fields(peak.start).month as usize;
    let peak_name = said.month_name(peak_month);
    let tall = CHART_HEIGHT * u;
    let gap = 5.0 * u;
    let column_w = (width - gap * 11.0) / 12.0;
    let accent_c = colour(accent);
    let bars: Vec<(f32, bool, bool, bool, String)> = months
        .months
        .iter()
        .enumerate()
        .map(|(index, month)| {
            let short = crate::stats::words::month_short(crate::stats::clock::Calendar::here().fields(month.start).month as usize);
            let going = Some(index) == months.going;
            let ahead = months.going.is_some_and(|going| index > going);
            ((3.0 * u).max((month.seconds / most) as f32 * tall), index == months.peak, going, ahead, crate::stats::period::narrow_month(&short))
        })
        .collect();
    let chart_h = tall + 18.0 * u;
    let mut column = Column::default();
    let soft = paint::ink(SOFT);
    let accent_ink = paint::ink(accent);
    column.block(0.0, width, chart_h, Place::Start, move |x, y| {
        for (index, (height, peaked, going, ahead, label)) in bars.iter().enumerate() {
            let left = x + index as f32 * (column_w + gap);
            let label = text::lay(label, &Style::new(9.5 * u, 800.0, if *peaked { accent_ink } else { soft }).line(13.0 * u).centred(), Some(column_w));
            let foot = y + chart_h - label.height - 5.0 * u;
            label.draw(canvas, left, foot + 5.0 * u);
            let top = if *ahead {
                let dot = 4.0 * u;
                canvas.draw_circle((left + column_w / 2.0, foot - dot / 2.0), dot / 2.0, &fill(white(0.32)));
                foot - dot
            } else {
                let rect = Rect::from_xywh(left, foot - height, column_w, *height);
                let corner = 4.0 * u;
                let rrect = skia_safe::RRect::new_rect_radii(rect, &[Point::new(corner, corner), Point::new(corner, corner), Point::new(0.0, 0.0), Point::new(0.0, 0.0)]);
                let mut tone = if *peaked { accent_c } else { white(0.32) };
                if *going {
                    tone = tone.with_a((f32::from(tone.a()) * GOING_FAINT) as u8);
                }
                canvas.draw_rrect(rrect, &fill(tone));
                foot - height
            };
            if *going {
                let dots = text::lay("•••", &Style::new(12.0 * u, 800.0, if *peaked { accent_ink } else { soft }).line(12.0 * u).spaced(1.0 * u).centred(), Some(column_w + 2.0 * gap));
                dots.draw(canvas, left - gap, top - 3.0 * u - dots.height);
            }
        }
    });
    let biggest = breaking_after_colon(&said.biggest_month(&peak_name, &sheet.spoken(peak.seconds, true)));
    column.text(canvas, text::lay(&biggest, &sheet.style(16.0, 700.0, WHITE).line(21.0 * u).centred(), Some(width)), 20.0 * u + sheet.pt(4.0));
    if let Some(song) = &months.song {
        let size = MONTH_COVER * u;
        let words_w = width - size - 12.0 * u;
        let over = text::cut(&upper(&said.most_in(&peak_name)), &sheet.style(10.0, 800.0, accent).spaced(2.0 * u), words_w, 1);
        let title = text::fitted(&song.title, &sheet.style(16.0, 600.0, WHITE), words_w, 1, false);
        let artist = song.artist.as_ref().map(|artist| text::cut(artist, &sheet.style(12.0, 400.0, SOFT), words_w, 1));
        let words_h = over.height + 3.0 * u + title.height + artist.as_ref().map_or(0.0, |a| a.height);
        let height = size.max(words_h);
        let image = sheet.cover(Some(&song.id)).cloned();
        let hair = sheet.pt(0.4);
        column.block(24.0 * u, width, height, Place::Start, move |x, y| {
            cover_or_empty(canvas, image.as_ref(), Rect::from_xywh(x, y + (height - size) / 2.0, size, size), size * 0.16, hair);
            let left = x + size + 12.0 * u;
            let mut at = y + (height - words_h) / 2.0;
            over.draw(canvas, left, at);
            at += over.height + 3.0 * u;
            title.draw(canvas, left, at);
            at += title.height;
            if let Some(artist) = &artist {
                artist.draw(canvas, left, at);
            }
        });
    }
    column
}

/// What kind of listener the period makes: its picture with something of the period's own in it,
/// its name in the poster type, a line on why, and the three measures as chips, its own filled in
/// the accent (Listener).
fn listener_of<'a>(sheet: &'a Sheet, listener: &crate::recap::more::Listener, width: f32, accent: &str) -> Column<'a> {
    let (u, canvas) = (sheet.u, sheet.canvas);
    let said = words();
    let ink = ink_on(&sheet.stops);
    let kind = said.listener(listener.kind);
    let mut column = Column::default();
    let scale = u * EMBLEM_SCALE;
    let (frame_w, frame_h) = (FRAME_W * scale, FRAME_H * scale);
    let pictures: Vec<Option<skia_safe::Image>> = listener.pictures.iter().map(|picture| sheet.artist(picture.name.as_deref(), picture.sample.as_deref()).cloned()).collect();
    let share = listener.chips.iter().find(|chip| chip.measure == "finished").map_or(1.0, |chip| chip.share) as f32;
    let badge = match (listener.kind, listener.times) {
        ("repeat", Some(times)) => Some((format!("{times}×"), 168.0, 150.0)),
        ("whole", _) => Some((format!("{}%", crate::stats::clock::js_round(f64::from(share) * 100.0)), 6.0, 170.0)),
        _ => None,
    };
    let kind_name = listener.kind;
    let (accent_c, ground) = (colour(accent), paint::ink(&sheet.stops[0]));
    column.block(0.0, frame_w, frame_h, Place::Centre, move |x, y| {
        let mut emblem = Emblem::new(kind_name, pictures.iter().map(Option::as_ref).collect(), share, accent_c);
        emblem.draw(canvas, x, y, frame_w, frame_h);
        if let Some((figure, left, top)) = &badge {
            let laid = text::lay(figure, &Style::new(26.0 * scale, 400.0, ground).poster().line(32.0 * scale), None);
            let rect = Rect::from_xywh(x + left * scale, y + top * scale, laid.widest + 18.0 * scale, laid.height);
            canvas.draw_rrect(skia_safe::RRect::new_rect_xy(rect, 10.0 * scale, 10.0 * scale), &fill(accent_c));
            laid.draw(canvas, rect.left + 9.0 * scale, rect.top);
        }
    });
    column.text(canvas, text::fitted(&upper(&kind.name), &sheet.style(60.0, 400.0, accent).poster().line(56.0 * u).centred(), width, 2, true), 14.0 * u);
    column.text(canvas, text::lay(&kind.line, &sheet.style(15.0, 700.0, WHITE).line(20.0 * u).centred(), Some(width)), 10.0 * u + sheet.pt(4.0));
    // The chips, wrapped and centred.
    let chips: Vec<(text::Laid, bool)> = listener
        .chips
        .iter()
        .enumerate()
        .map(|(index, chip)| {
            let share = crate::words::format::percent(crate::stats::clock::js_round(chip.share * 100.0));
            let tone = if index == 0 { ink.as_str() } else { WHITE };
            (text::lay(&said.listener_chip(chip.measure, &share), &sheet.style(12.5, 800.0, tone).line(17.0 * u), None), index == 0)
        })
        .collect();
    let gap = 8.0 * u;
    let mut lines: Vec<Vec<(text::Laid, bool)>> = vec![Vec::new()];
    let mut across = 0.0;
    for (laid, first) in chips {
        let w = laid.widest + 24.0 * u;
        if across > 0.0 && across + gap + w > width {
            lines.push(Vec::new());
            across = 0.0;
        }
        across += if across > 0.0 { gap + w } else { w };
        lines.last_mut().expect("a line").push((laid, first));
    }
    for (at, line) in lines.into_iter().enumerate() {
        let h = line.first().map_or(0.0, |(laid, _)| laid.height) + 12.0 * u;
        let w: f32 = line.iter().map(|(laid, _)| laid.widest + 24.0 * u).sum::<f32>() + gap * (line.len().saturating_sub(1)) as f32;
        let ring = colour(accent);
        column.block(if at == 0 { 18.0 * u } else { gap }, w, h, Place::Centre, move |x, y| {
            let mut left = x;
            for (laid, filled) in &line {
                let chip_w = laid.widest + 24.0 * u;
                let rect = Rect::from_xywh(left, y, chip_w, h);
                let pill = skia_safe::RRect::new_rect_xy(rect, h / 2.0, h / 2.0);
                if *filled {
                    canvas.draw_rrect(pill, &fill(ring));
                }
                let border = 1.5 * u;
                canvas.draw_rrect(skia_safe::RRect::new_rect_xy(rect.with_inset((border / 2.0, border / 2.0)), h / 2.0, h / 2.0), &paint::stroke(ring, border));
                laid.draw(canvas, left + 12.0 * u, y + 6.0 * u);
                left += chip_w + gap;
            }
        });
    }
    column
}

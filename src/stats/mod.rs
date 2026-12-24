//! The Stats tab, as the phone's StatsScreen has it (src/screens/ListeningScreen.tsx): a period
//! and which reading of it, chosen on the bar and kept under the phone's settings; the history
//! read for it in the background, all at once, a reading overtaken by a later one let go; and
//! what the page shows worked out from that reading here (`view`), the page only laying it out.
//!
//! The phone's pure parts are ported whole and held to its own outputs: the calendar of periods
//! and columns (`period`, period.ts), counting by artist (`artists`, artists.ts) and the readings
//! of the history (`history`, db/history.ts and topGenres). The Recap is `crate::recap`; the page
//! itself is the window's (crates/app, stats/).

pub mod artists;
pub mod clock;
pub mod history;
pub mod period;
pub mod words;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::time::Duration;

use chrono::TimeZone;
use rusqlite::Connection;

use crate::credit::Verdicts;
use artists::RankBy;
use clock::Calendar;
use history::{Summary, TopEntry};
use period::{Bucket, Listen, PeriodId, Tally, Which, change_between, format_duration, format_hour, tally};

/// How long a reading of the history stands for with nothing played since: the periods are
/// told by the clock as well (STILL_FRESH_MS).
pub const STILL_FRESH: Duration = Duration::from_secs(5 * 60);

/// How many of the most played each chart shows.
pub const TOP: usize = 8;

/// How many figures stand side by side: four, as the phone's tiles each take 22% of the row.
pub const FIGURES_IN_A_ROW: usize = 4;

/// A column with something in it is never invisible, however small its share (MIN_VISIBLE).
pub const MIN_VISIBLE: f32 = 0.025;

/// What the chart's columns measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Time,
    Plays,
}

/// One reading of the history for a period (Data on the phone).
#[derive(Debug, Clone)]
pub struct Reading {
    pub id: PeriodId,
    pub which: Which,
    pub at: i64,
    pub title: String,
    pub summary: Summary,
    pub before: Option<Summary>,
    /// How long the period before ran, and what was played in it, for the figures that are
    /// worked out from the listens themselves.
    pub before_days: i64,
    pub before_listens: Vec<Listen>,
    pub buckets: Vec<Bucket>,
    pub totals: Vec<Tally>,
    pub listens: Vec<Listen>,
    pub tracks: Vec<TopEntry>,
    pub artists: Vec<TopEntry>,
    pub genres: Vec<TopEntry>,
    /// When the first listen of all was: none where nothing has ever been listened to.
    pub first: Option<i64>,
}

/// Reads the history for [id] read as [which], at [at], by one clock for the whole read: a
/// period asked for at 23:59:59.999 and a chart built a moment later would describe two days.
/// [names] is what the library calls its tracks now, by id.
pub fn read<Z: TimeZone>(
    database: &Connection,
    calendar: &Calendar<Z>,
    id: PeriodId,
    which: Which,
    at: i64,
    names: &HashMap<String, (String, Option<String>)>,
) -> rusqlite::Result<Reading> {
    let range = calendar.range_of(id, at, which);
    let earlier = calendar.previous_range(id, at, which);
    let verdicts = Verdicts::read(database);
    let first = history::first_play_at(database)?;
    let listens = history::listens(database, range, &[])?;
    let summary = history::summarize(database, range, &verdicts, &[])?;
    let before = earlier.map(|earlier| history::summarize(database, earlier, &verdicts, &[])).transpose()?;
    let before_listens = earlier.map(|earlier| history::listens(database, earlier, &[])).transpose()?.unwrap_or_default();
    let tracks = named_now(history::top_tracks(database, TOP as i64, range, RankBy::Plays, &[])?, names);
    let artists = history::top_artists(database, TOP, range, RankBy::Plays, &verdicts, &[])?;
    // Genres come from what lookups wrote down, so only for tracks that have been looked up.
    let genres = history::top_genres(database, TOP as i64, range, RankBy::Plays, &[])?;
    let buckets = calendar.buckets_of(id, at, first, which);
    let totals = tally(&listens, &buckets);
    Ok(Reading {
        id,
        which,
        at,
        title: calendar.title_of(id, at, which),
        summary,
        before,
        before_days: earlier.map_or(0, |earlier| calendar.days_in(earlier)),
        before_listens,
        buckets,
        totals,
        listens,
        tracks,
        artists,
        genres,
        first,
    })
}

/// The charts of tracks under the names they go by now (namedNow): a track still in the library
/// is called what the library calls it.
fn named_now(entries: Vec<TopEntry>, names: &HashMap<String, (String, Option<String>)>) -> Vec<TopEntry> {
    entries
        .into_iter()
        .map(|entry| match names.get(&entry.key) {
            Some((title, artist)) => TopEntry { label: title.clone(), detail: artist.clone().or(entry.detail.clone()), ..entry },
            None => entry,
        })
        .collect()
}

/// A column as the chart is given it.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub share: f32,
    pub label: String,
    pub major: bool,
    pub long: String,
    pub said: String,
}

/// One chart of the most played.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub heading: String,
    pub empty: String,
    /// Each row an artist, whose page it opens (the phone's Row: `of === 'artists'`).
    pub opens: bool,
    pub rows: Vec<(String, String, String, f32)>,
}

/// What the page shows of a reading, in words: everything but the laying out.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub ever: bool,
    pub title: String,
    pub headline: String,
    pub change: Option<(String, bool)>,
    pub against: String,
    pub quiet: String,
    pub columns: Vec<Column>,
    pub current: Option<usize>,
    pub chart_label: String,
    /// Label, value, what it was ("" where that says nothing).
    pub figures: Vec<(String, String, String)>,
    pub lists: Vec<List>,
}

/// What the page shows of [reading], its chart measuring [metric] (the phone's render).
pub fn view<Z: TimeZone>(calendar: &Calendar<Z>, reading: &Reading, metric: Metric) -> View {
    let summary = &reading.summary;
    let change = reading.before.as_ref().and_then(|before| change_between(summary.total_seconds, before.total_seconds));
    let days = calendar.counted_days(&reading.buckets, reading.at, reading.first);

    let values: Vec<f64> = reading
        .totals
        .iter()
        .map(|total| if metric == Metric::Time { total.seconds } else { total.plays as f64 })
        .collect();
    let max = values.iter().copied().fold(0.0, f64::max);
    let said = |value: f64| if metric == Metric::Time { format_duration(value) } else { words::plays_count(value as i64) };
    let columns = reading
        .buckets
        .iter()
        .zip(&values)
        .map(|(bucket, &value)| Column {
            share: share(value, max),
            label: bucket.label.clone(),
            major: bucket.major,
            long: long_label(calendar, bucket),
            said: said(value),
        })
        .collect();
    let metric_word = if metric == Metric::Time { words::words().screen.time.clone() } else { words::words().screen.plays.clone() };

    // The same seven figures for the period before, or nothing where there is no period before.
    let finished = |s: &Summary| {
        (s.play_count > 0).then(|| words::percent(clock::js_round(s.completed_count as f64 / s.play_count as f64 * 100.0)))
    };
    let hour_label = |hour: Option<usize>| hour.map_or_else(|| "—".to_string(), format_hour);
    let streak_label = |days: i64| if days == 0 { "—".to_string() } else { words::days(days) };
    let was: Option<[Option<String>; 7]> = reading.before.as_ref().map(|before| {
        [
            Some(words::number(before.play_count as f64)),
            Some(words::number(before.distinct_tracks as f64)),
            Some(words::number(before.distinct_artists as f64)),
            finished(before),
            (reading.before_days > 0).then(|| format_duration(before.total_seconds / reading.before_days as f64)),
            Some(hour_label(calendar.busiest_hour(&reading.before_listens))),
            Some(streak_label(calendar.longest_streak(&reading.before_listens))),
        ]
    });
    let now = [
        (words::words().figures.plays.clone(), words::number(summary.play_count as f64)),
        (words::words().figures.tracks.clone(), words::number(summary.distinct_tracks as f64)),
        (words::words().figures.artists.clone(), words::number(summary.distinct_artists as f64)),
        (words::words().figures.finished.clone(), finished(summary).unwrap_or_else(|| "—".into())),
        (words::words().figures.a_day.clone(), if days > 0 { format_duration(summary.total_seconds / days as f64) } else { "—".into() }),
        (words::words().figures.peak_hour.clone(), hour_label(calendar.busiest_hour(&reading.listens))),
        (words::words().figures.streak.clone(), streak_label(calendar.longest_streak(&reading.listens))),
    ];
    let figures = now
        .into_iter()
        .enumerate()
        .map(|(at, (label, value))| {
            // A dash says the earlier period had nothing to say, and "was —" less than a blank.
            let before = was.as_ref().and_then(|was| was[at].clone()).filter(|before| before != "—");
            (label.to_string(), value, before.map_or_else(String::new, |before| words::was(&before)))
        })
        .collect();

    let list = |heading: &str, entries: &[TopEntry], empty: &str, opens: bool| List {
        heading: heading.into(),
        empty: empty.into(),
        opens,
        rows: entries
            .iter()
            .map(|entry| {
                let first = entries[0].play_count.max(1) as f32;
                (entry.label.clone(), entry.detail.clone().unwrap_or_default(), format!("{}×", entry.play_count), entry.play_count as f32 / first)
            })
            .collect(),
    };

    View {
        ever: reading.first.is_some(),
        title: reading.title.clone(),
        headline: format_duration(summary.total_seconds),
        change: change.map(|change| (words::change_figure(change), change >= 0)),
        against: words::against(
            &period::comparison_of(reading.id, reading.which),
            reading.before.as_ref().map(|before| format_duration(before.total_seconds)).as_deref(),
        ),
        quiet: if summary.play_count == 0 { words::words().screen.nothing_yet.clone().into() } else { " ".into() },
        columns,
        current: reading.buckets.iter().position(|bucket| reading.at >= bucket.start && reading.at < bucket.end),
        chart_label: format!("{metric_word} · {}", reading.title),
        figures,
        lists: vec![
            list(&words::words().screen.lists.tracks, &reading.tracks, &words::words().screen.nothing_in_period, false),
            list(&words::words().screen.lists.artists, &reading.artists, &words::words().screen.nothing_in_period, true),
            list(&words::words().screen.lists.genres, &reading.genres, &words::words().screen.look_up_for_genres, false),
        ],
    }
}

/// How much of the plot a value fills, never quite nothing when it is not (share).
fn share(value: f64, max: f64) -> f32 {
    if max <= 0.0 || value <= 0.0 {
        return 0.0;
    }
    ((value / max) as f32).max(MIN_VISIBLE)
}

/// `Thursday 24 September`, `September 2026`: the column said in full, told an hour, a day, a
/// month or a year by how much it covers (longLabel).
fn long_label<Z: TimeZone>(calendar: &Calendar<Z>, bucket: &Bucket) -> String {
    let start = calendar.fields(bucket.start);
    let span = bucket.end - bucket.start;
    if span <= 60 * 60 * 1000 + 1 {
        format!("{:02}:00", start.hour)
    } else if span <= 25 * 60 * 60 * 1000 {
        words::chart_day(start)
    } else if span <= 32 * 24 * 60 * 60 * 1000 {
        words::chart_month(start)
    } else {
        start.year.to_string()
    }
}

/// Which columns are named (the phone's `labelled`): the one being read first, keeping its
/// place, then each worth naming that stands far enough from those already named. [step] is how
/// far apart the columns stand, [room] how wide a name is.
pub fn labelled(buckets: &[Bucket], step: f32, room: f32, touched: Option<usize>) -> Vec<i32> {
    if step <= 0.0 || buckets.is_empty() {
        return Vec::new();
    }
    let mut placed: Vec<usize> = touched.filter(|&t| t < buckets.len()).into_iter().collect();
    for (index, bucket) in buckets.iter().enumerate() {
        if bucket.major && placed.iter().all(|&taken| (index as f32 - taken as f32).abs() * step >= room) {
            placed.push(index);
        }
    }
    placed.sort_unstable();
    placed.into_iter().map(|index| index as i32).collect()
}


//! The cards of a recap, in the order they are read: the phone's src/lib/stats/report.ts
//! (buildReport, namedNow, wallOf, the choices it is drawn by), ported whole. Each card says one
//! thing; a card with nothing behind it is left out rather than shown empty.

use std::collections::{HashMap, HashSet};

use chrono::TimeZone;
use serde::Serialize;

use super::more::{self, More};
use super::tapes::{TapeLine, TapesRecap};
use super::words::words;
use crate::credit::split_credit;
use crate::stats::artists::{RankBy, heavier};
use crate::stats::clock::{Calendar, js_round};
use crate::stats::history::{Summary, TopEntry};
use crate::stats::period::{Listen, PeriodId, Which, change_between, comparison_of, format_duration, format_hour};
use crate::text::{fold_for_match, plain_title};

/// How many entries a chart of the period's best gets, unless ten are chosen (RANKED).
pub const RANKED: usize = 5;

/// How many sounds the recap shows, whatever the charts are set to: the golden rectangle's
/// squares (GENRES_SHOWN).
pub const GENRES_SHOWN: usize = 10;

/// Nothing worth calling a report under this many plays (ENOUGH_PLAYS).
const ENOUGH_PLAYS: i64 = 3;

/// How many tapes the list of them names (TAPES_LISTED).
const TAPES_LISTED: usize = 3;

/// The shapes a recap can be written out as (RECAP_SIZES), its pixels: a story, a post as
/// Instagram shows it largest, a square. Only a story keeps its ends clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Story,
    Post,
    Square,
}

impl Size {
    pub fn pixels(self) -> (u32, u32) {
        match self {
            Size::Story => (1080, 1920),
            Size::Post => (1080, 1350),
            Size::Square => (1080, 1080),
        }
    }

    pub fn named(name: &str) -> Option<Size> {
        Some(match name {
            "story" => Size::Story,
            "post" => Size::Post,
            "square" => Size::Square,
            _ => return None,
        })
    }
}

/// What a card is coloured by: the cover it is about, its own fixed palette, or three stops
/// worked out from the app's theme.
#[derive(Debug, Clone, PartialEq)]
pub enum Colours {
    Cover,
    Palette,
    Theme(super::palette::Stops),
}

/// What is behind the writing on a card without a ground of its own (GROUNDS, ground.ts).
pub const GROUNDS: [&str; 7] = ["gradient", "stripes", "grooves", "wave", "shapes", "dots", "blurred"];

/// How a recap's cards are drawn, as chosen on its page (RecapLook).
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The time in hours and minutes rather than in minutes.
    pub hours: bool,
    /// Whether a chart's rows say how many times.
    pub plays: bool,
    /// Whether a chart's rows say the time listened.
    pub minutes: bool,
    pub rows: usize,
    /// How strong the wall of covers is behind the opening, nought for none.
    pub wall: f64,
    pub name: bool,
    pub date: bool,
    pub home: bool,
    pub colours: Colours,
    /// The theme's accent, for the bright field of a card whose cover has no colour of its own.
    pub accent: String,
    pub backdrop: &'static str,
    pub size: Size,
    pub totals: bool,
    pub compare: bool,
    pub daily: bool,
}

/// As the recap is drawn when nothing has been chosen (PLAIN_LOOK).
#[cfg(any(test, feature = "testing"))]
pub fn plain_look() -> Look {
    Look {
        hours: false,
        plays: false,
        minutes: true,
        rows: RANKED,
        wall: 0.18,
        name: true,
        date: true,
        home: true,
        colours: Colours::Cover,
        accent: "#8E36D9".into(),
        backdrop: "gradient",
        size: Size::Story,
        totals: false,
        compare: false,
        daily: true,
    }
}

/// What is kept off a recap's charts and its last card (RecapHidden): songs by id and artists
/// by name, folded, an artist's songs with them. The totals still count them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hidden {
    pub tracks: Vec<String>,
    pub artists: Vec<String>,
}

/// Whether a song is kept off the recap, by its id or by an artist its credit names (hidesSong).
pub fn hides_song(hidden: &Hidden) -> impl Fn(&str, Option<&str>) -> bool + '_ {
    let ids: HashSet<&str> = hidden.tracks.iter().map(String::as_str).collect();
    let names: HashSet<String> = hidden.artists.iter().map(|name| fold_for_match(name)).collect();
    move |id, credit| {
        (!ids.is_empty() || !names.is_empty())
            && (ids.contains(id) || split_credit(credit, None).iter().any(|name| names.contains(&fold_for_match(name))))
    }
}

/// The charts without what is hidden (withoutHidden).
pub fn without_hidden(entries: &[TopEntry], tracks: bool, hidden: &Hidden) -> Vec<TopEntry> {
    if tracks {
        let hides = hides_song(hidden);
        return entries.iter().filter(|entry| !hides(&entry.key, entry.detail.as_deref())).cloned().collect();
    }
    let names: HashSet<String> = hidden.artists.iter().map(|name| fold_for_match(name)).collect();
    entries.iter().filter(|entry| !names.contains(&fold_for_match(&entry.key))).cloned().collect()
}

/// Each card's own heading, for what a heading written over it falls back to (headingOf).
pub fn heading_of(card: &str, period: PeriodId) -> String {
    let said = words();
    match card {
        "first" => said.first_heading(period),
        "tracks" => said.tracks_heading.clone(),
        "obsession" => said.obsession_heading.clone(),
        "artists" => said.artists_heading.clone(),
        "newFaces" => said.new_faces_heading.clone(),
        "album" => said.album_heading(period),
        "genres" => said.genres_heading.clone(),
        "clock" => said.clock_heading.clone(),
        "months" => said.months_heading.clone(),
        "numbers" => said.numbers_heading.clone(),
        _ => said.listener_heading.clone(),
    }
}

/// Whole minutes in [seconds], as a recap counts them (minutesIn).
pub fn minutes_in(seconds: f64) -> i64 {
    js_round(seconds / 60.0) as i64
}

/// Whether there is a report worth offering at all (worthReporting).
pub fn worth_reporting(summary: &Summary) -> bool {
    summary.play_count >= ENOUGH_PLAYS
}

/// One row of a chart (RankedEntry).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankedEntry {
    pub key: String,
    pub label: String,
    pub detail: Option<String>,
    pub plays: i64,
    pub seconds: f64,
    /// Share of the leader, 0..1.
    pub share: f64,
    /// A track to take a cover from.
    pub sample: Option<String>,
}

/// One figure on the card of them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub label: String,
    pub value: String,
}

/// One card of the report, with the cover it takes its colours from (ReportCard).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub tint: Option<String>,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Body {
    Opening {
        title: String,
        seconds: f64,
        change: Option<i64>,
        comparison: String,
        wall: Vec<String>,
    },
    Ranking {
        of: &'static str,
        heading: String,
        lead: String,
        entries: Vec<RankedEntry>,
        total: f64,
    },
    Clock {
        heading: String,
        lead: String,
        hours: Vec<f64>,
        peak: Option<usize>,
        daily: Option<f64>,
        total: f64,
    },
    Numbers {
        heading: String,
        items: Vec<Item>,
        wall: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Closing {
        title: String,
        seconds: f64,
        track: Option<String>,
        artist: Option<String>,
        track_seconds: f64,
        artist_seconds: f64,
        sample: Option<String>,
        artist_sample: Option<String>,
    },
    First {
        heading: String,
        #[serde(flatten)]
        first: more::First,
    },
    Obsession {
        heading: String,
        #[serde(flatten)]
        obsession: more::Obsession,
    },
    NewFaces {
        heading: String,
        #[serde(flatten)]
        faces: more::NewFaces,
    },
    Album {
        heading: String,
        name: String,
        artist: Option<String>,
        seconds: f64,
        sample: String,
        rest: Vec<more::AlbumAfter>,
    },
    Months {
        heading: String,
        #[serde(flatten)]
        months: more::Months,
    },
    Listener {
        heading: String,
        #[serde(flatten)]
        listener: more::Listener,
    },
    Tapes {
        heading: String,
        lead: String,
        seconds: f64,
        heard: usize,
        finished: usize,
        lines: Vec<TapeLine>,
    },
    Tape {
        heading: String,
        lead: String,
        seconds: f64,
        line: TapeLine,
        rest: Vec<String>,
    },
}

impl Card {
    /// What the card is, as the phone names its kinds (and a chart by what it is of).
    pub fn kind(&self) -> &'static str {
        match &self.body {
            Body::Opening { .. } => "opening",
            Body::Ranking { of, .. } => of,
            Body::Clock { .. } => "clock",
            Body::Numbers { .. } => "numbers",
            Body::Closing { .. } => "closing",
            Body::First { .. } => "first",
            Body::Obsession { .. } => "obsession",
            Body::NewFaces { .. } => "newFaces",
            Body::Album { .. } => "album",
            Body::Months { .. } => "months",
            Body::Listener { .. } => "listener",
            Body::Tapes { .. } => "tapes",
            Body::Tape { .. } => "tape",
        }
    }
}

/// What a recap is made from (ReportInput).
pub struct Input<'a> {
    pub period: PeriodId,
    pub which: Which,
    pub at: i64,
    pub summary: &'a Summary,
    pub before: Option<&'a Summary>,
    pub listens: &'a [Listen],
    pub tracks: &'a [TopEntry],
    pub artists: &'a [TopEntry],
    pub genres: &'a [TopEntry],
    /// Days the period has actually covered, for the daily average.
    pub days: i64,
    pub rank_by: RankBy,
    pub look: &'a Look,
    /// Headings written over the cards' own, by card; one left out or empty is the card's own.
    pub headings: &'a HashMap<String, String>,
    pub hidden: &'a Hidden,
    pub tapes: Option<&'a TapesRecap>,
    pub more: Option<&'a More>,
    /// Those of the later cards turned off; one left out is on.
    pub cards_on: &'a HashMap<String, bool>,
    /// The covers behind the opening card and the figures, as tracks; empty, the top tracks'.
    pub wall: &'a [String],
}

/// A chart of tracks under the names they go by now (namedNow): a track still in the library is
/// called what the library calls it; one no longer there what it was when last played, without
/// what an upload said of itself.
pub fn named_now(entries: Vec<TopEntry>, now: &dyn Fn(&str) -> Option<(String, Option<String>)>) -> Vec<TopEntry> {
    entries
        .into_iter()
        .map(|entry| match now(&entry.key) {
            Some((title, artist)) => TopEntry { label: title, detail: artist.or(entry.detail.clone()), ..entry },
            None => TopEntry { label: plain_title(&entry.label, entry.detail.as_deref()), ..entry },
        })
        .collect()
}

/// How many rows of three the wall of covers is, for its tiles to be as near square as a card of
/// [shape] lets them (wallRows).
pub fn wall_rows(shape: f64) -> usize {
    (js_round(3.0 * shape) as usize).max(5)
}

/// The tracks whose covers make the wall: in the order given, the first of each album, as many
/// as [count] (wallOf).
pub fn wall_of(ids: &[String], album_of: &dyn Fn(&str) -> Option<String>, count: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        if out.len() >= count {
            break;
        }
        let key = match album_of(id) {
            Some(album) => format!("album\u{0}{album}"),
            None => format!("track\u{0}{id}"),
        };
        if seen.insert(key) {
            out.push(id.clone());
        }
    }
    out
}

/// The wall a recap was given, or else its top tracks', without the songs hidden from it.
fn wall_for(input: &Input) -> Vec<String> {
    let all: Vec<String> =
        if input.wall.is_empty() { input.tracks.iter().filter_map(|entry| entry.sample.clone()).collect() } else { input.wall.to_vec() };
    all.into_iter().filter(|id| !input.hidden.tracks.contains(id)).collect()
}

/// The top of a chart, in the order [by], each with its share of the leader (rank).
fn rank(entries: &[TopEntry], by: RankBy, rows: usize) -> Vec<RankedEntry> {
    let mut top: Vec<&TopEntry> = entries.iter().collect();
    top.sort_by(|a, b| heavier(by, (a.play_count, a.total_seconds), (b.play_count, b.total_seconds)));
    top.truncate(rows);
    let measure = |entry: &TopEntry| if by == RankBy::Time { entry.total_seconds } else { entry.play_count as f64 };
    let leader = top.first().map_or(0.0, |entry| measure(entry));
    top.into_iter()
        .map(|entry| RankedEntry {
            key: entry.key.clone(),
            label: entry.label.clone(),
            detail: entry.detail.clone(),
            plays: entry.play_count,
            seconds: entry.total_seconds,
            share: if leader > 0.0 { measure(entry) / leader } else { 0.0 },
            sample: entry.sample.clone(),
        })
        .collect()
}

/// Seconds listened in each hour of the day, summed across the period (hoursOf).
pub fn hours_of<Z: TimeZone>(calendar: &Calendar<Z>, listens: &[Listen]) -> Vec<f64> {
    let mut hours = vec![0.0; 24];
    for listen in listens {
        hours[calendar.fields(listen.at).hour as usize] += listen.seconds;
    }
    hours
}

/// The cards for a period, in the order they are read (buildReport).
pub fn build_report<Z: TimeZone>(calendar: &Calendar<Z>, input: &Input) -> Vec<Card> {
    let summary = input.summary;
    let (period, which, at) = (input.period, input.which, input.at);
    let mut cards = Vec::new();
    let said = words();
    let figures = crate::stats::words::words();
    let by = input.rank_by;
    let titled = |card: &str| {
        input
            .headings
            .get(card)
            .map(|heading| crate::text::trim_js(heading).to_string())
            .filter(|heading| !heading.is_empty())
            .unwrap_or_else(|| heading_of(card, period))
    };
    let more = input.more;
    let on = |card: &str| input.cards_on.get(card) != Some(&false);
    let look = input.look;
    let tracks = rank(&without_hidden(input.tracks, true, input.hidden), by, look.rows);
    let sample = |at: usize| tracks.get(at).and_then(|entry| entry.sample.clone());
    let leading = || sample(0);

    cards.push(Card {
        tint: leading(),
        body: Body::Opening {
            title: calendar.title_of(period, at, which),
            seconds: summary.total_seconds,
            change: input.before.and_then(|before| change_between(summary.total_seconds, before.total_seconds)),
            comparison: comparison_of(period, which),
            wall: wall_for(input),
        },
    });
    if let Some(first) = more.and_then(|more| more.first.as_ref()).filter(|_| on("first")) {
        cards.push(Card { tint: Some(first.song.id.clone()), body: Body::First { heading: titled("first"), first: first.clone() } });
    }
    if !tracks.is_empty() {
        cards.push(Card {
            tint: tracks[0].sample.clone(),
            body: Body::Ranking {
                of: "tracks",
                heading: titled("tracks"),
                lead: said.tracks_lead(period, which),
                entries: tracks.clone(),
                total: summary.total_seconds,
            },
        });
    }
    if let Some(obsession) = more.and_then(|more| more.obsession.as_ref()).filter(|_| on("obsession")) {
        cards.push(Card {
            tint: Some(obsession.song.id.clone()),
            body: Body::Obsession { heading: titled("obsession"), obsession: obsession.clone() },
        });
    }
    let artists = rank(&without_hidden(input.artists, false, input.hidden), by, look.rows);
    if !artists.is_empty() {
        cards.push(Card {
            tint: artists[0].sample.clone(),
            body: Body::Ranking {
                of: "artists",
                heading: titled("artists"),
                lead: said.artists_lead(period, which),
                entries: artists.clone(),
                total: summary.total_seconds,
            },
        });
    }
    if let Some(faces) = more.and_then(|more| more.new_faces.as_ref()).filter(|_| on("newFaces")) {
        cards.push(Card {
            tint: faces.stuck.as_ref().and_then(|stuck| stuck.sample.clone()),
            body: Body::NewFaces { heading: titled("newFaces"), faces: faces.clone() },
        });
    }
    if let Some(album) = more.and_then(|more| more.album.as_ref()).filter(|_| on("album")) {
        cards.push(Card {
            tint: Some(album.sample.clone()),
            body: Body::Album {
                heading: titled("album"),
                name: album.name.clone(),
                artist: album.artist.clone(),
                seconds: album.seconds,
                sample: album.sample.clone(),
                rest: album.rest.clone(),
            },
        });
    }
    // Ten whatever the charts are set to: the golden rectangle's squares want the turns.
    let genres = rank(input.genres, by, GENRES_SHOWN);
    if !genres.is_empty() {
        cards.push(Card {
            tint: genres[0].sample.clone(),
            body: Body::Ranking {
                of: "genres",
                heading: titled("genres"),
                lead: said.genres_lead(period, which),
                entries: genres,
                total: summary.total_seconds,
            },
        });
    }

    let hours = hours_of(calendar, input.listens);
    let peak = calendar.busiest_hour(input.listens);
    // Only where the day has some shape to it.
    if hours.iter().any(|&seconds| seconds > 0.0)
        && let Some(peak) = peak
    {
        cards.push(Card {
            // The runner-up, so two cards in a row are not the same colour.
            tint: sample(1).or_else(leading),
            body: Body::Clock {
                heading: titled("clock"),
                lead: said.clock_lead(&format_hour(peak)),
                hours,
                peak: Some(peak),
                daily: (input.days > 0).then(|| summary.total_seconds / input.days as f64),
                total: summary.total_seconds,
            },
        });
    }

    if let Some(months) = more.and_then(|more| more.months.as_ref()).filter(|_| on("months")) {
        cards.push(Card {
            tint: months.song.as_ref().map(|song| song.id.clone()).or_else(leading),
            body: Body::Months { heading: titled("months"), months: months.clone() },
        });
    }

    let streak = calendar.longest_streak(input.listens);
    let mut items = vec![
        // The time first, the headline: in minutes, the figure people post, unless hours.
        if look.hours {
            Item { label: said.figures.listened.clone(), value: format_duration(summary.total_seconds) }
        } else {
            Item { label: said.figures.minutes.clone(), value: minutes_in(summary.total_seconds).to_string() }
        },
        Item { label: figures.figures.plays.clone(), value: summary.play_count.to_string() },
        Item { label: figures.figures.tracks.clone(), value: summary.distinct_tracks.to_string() },
        Item { label: figures.figures.artists.clone(), value: summary.distinct_artists.to_string() },
    ];
    if summary.play_count > 0 {
        items.push(Item {
            label: figures.figures.finished.clone(),
            value: crate::words::format::percent(js_round(summary.completed_count as f64 / summary.play_count as f64 * 100.0)),
        });
    }
    if input.days > 0 {
        let daily = summary.total_seconds / input.days as f64;
        // In the recap's time, minutes ungrouped and short, as its tile is narrow.
        items.push(Item {
            label: figures.figures.a_day.clone(),
            value: if look.hours { format_duration(daily) } else { said.minutes_short(minutes_in(daily)) },
        });
    }
    // A streak only once it is longer than the one day any listening at all produces.
    if streak > 1 {
        items.push(Item { label: figures.figures.streak.clone(), value: said.streak_days(streak) });
    }
    cards.push(Card { tint: sample(2).or_else(leading), body: Body::Numbers { heading: titled("numbers"), items, wall: wall_for(input) } });

    if let Some(listener) = more.and_then(|more| more.listener.as_ref()).filter(|_| on("listener")) {
        cards.push(Card {
            tint: sample(3).or_else(leading),
            body: Body::Listener { heading: titled("listener"), listener: listener.clone() },
        });
    }

    let track_sample = tracks.first().and_then(|entry| entry.sample.clone());
    let artist_sample = artists.first().and_then(|entry| entry.sample.clone());
    cards.push(Card {
        tint: leading(),
        body: Body::Closing {
            title: calendar.title_of(period, at, which),
            seconds: summary.total_seconds,
            track: tracks.first().map(|entry| entry.label.clone()),
            artist: artists.first().map(|entry| entry.label.clone()),
            track_seconds: tracks.first().map_or(0.0, |entry| entry.seconds),
            artist_seconds: artists.first().map_or(0.0, |entry| entry.seconds),
            sample: track_sample.clone(),
            artist_sample: artist_sample.filter(|sample| Some(sample) != track_sample.as_ref()),
        },
    });

    // The tapes at the end, on cards of their own.
    if let Some(tapes) = input.tapes.filter(|tapes| !tapes.lines.is_empty()) {
        let top = &tapes.lines[0];
        cards.push(Card {
            tint: Some(top.sample.clone()),
            body: Body::Tapes {
                heading: said.tapes_heading.clone(),
                lead: said.tapes_lead.clone(),
                seconds: tapes.seconds,
                heard: tapes.heard,
                finished: tapes.finished,
                lines: tapes.lines.iter().take(TAPES_LISTED).cloned().collect(),
            },
        });
        cards.push(Card {
            tint: Some(top.sample.clone()),
            body: Body::Tape {
                heading: said.tapes_heading.clone(),
                lead: said.tape_lead.clone(),
                seconds: tapes.seconds,
                line: top.clone(),
                rest: tapes.lines.iter().skip(1).map(|line| line.name.clone()).collect(),
            },
        });
    }
    cards
}

//! What the Recap says, in the language in use: the phone's own lines (its i18n/<id>/stats.ts,
//! `stats.report`, `stats.cards`, the words' `recap` part). A line made from a name has its
//! slot (`{hour}`, `{amount}`), one made from a count is said as the language says one.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::stats::period::{PeriodId, Which};
use crate::words::Counted;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub recap: String,
    pub open_recap: String,
    pub tracks_heading: String,
    tracks_lead: HashMap<String, HashMap<String, String>>,
    pub artists_heading: String,
    artists_lead: HashMap<String, HashMap<String, String>>,
    pub genres_heading: String,
    genres_lead: HashMap<String, HashMap<String, String>>,
    pub clock_heading: String,
    clock_lead: String,
    pub numbers_heading: String,
    pub tapes_heading: String,
    pub tapes_lead: String,
    pub tape_lead: String,
    streak_days: Counted,
    first_heading: HashMap<String, String>,
    pub obsession_heading: String,
    pub new_faces_heading: String,
    album_heading: HashMap<String, String>,
    pub months_heading: String,
    pub listener_heading: String,
    pub figures: Figures,
    pub listened_for: String,
    change_up: String,
    change_down: String,
    plays: Counted,
    minutes_word: Counted,
    minutes_short: Counted,
    minutes: Counted,
    per_day: String,
    total: String,
    pub most_played: String,
    pub most_played_artist: String,
    tapes_count: Counted,
    pub tape_finished: String,
    episodes: Counted,
    progress_in: String,
    and_more: String,
    ended_with: String,
    obsession_line: Counted,
    pub obsession_one_day: String,
    new_faces_word: Counted,
    pub stuck: String,
    biggest_month: String,
    most_in: String,
    listeners: HashMap<String, Kind>,
    listener_chips: HashMap<String, String>,
    date: Vec<String>,
    month_name: Vec<String>,
    which: Counted,
    pub save: String,
    photos_named: Counted,
    photos_unnamed: Counted,
    /// The recap's own choices' words (stats.customize), by the phone's names for them.
    customize: HashMap<String, String>,
    pub customize_label: String,
}

#[derive(Deserialize)]
pub struct Figures {
    pub minutes: String,
    pub listened: String,
}

/// A kind of listener: its name and a line on why.
#[derive(Deserialize, Clone)]
pub struct Kind {
    pub name: String,
    pub line: String,
}

/// The Recap's words in the language in use.
pub fn words() -> Arc<Words> {
    crate::words::part("recap")
}

fn period_key(id: PeriodId) -> &'static str {
    id.id()
}

fn of(by: &HashMap<String, HashMap<String, String>>, id: PeriodId, which: Which) -> String {
    by.get(period_key(id)).and_then(|by| by.get(which.id())).cloned().unwrap_or_default()
}

impl Words {
    pub fn tracks_lead(&self, id: PeriodId, which: Which) -> String {
        of(&self.tracks_lead, id, which)
    }
    pub fn artists_lead(&self, id: PeriodId, which: Which) -> String {
        of(&self.artists_lead, id, which)
    }
    pub fn genres_lead(&self, id: PeriodId, which: Which) -> String {
        of(&self.genres_lead, id, which)
    }
    pub fn clock_lead(&self, hour: &str) -> String {
        crate::words::put(&self.clock_lead, &[("hour", hour)])
    }
    pub fn streak_days(&self, count: i64) -> String {
        self.streak_days.say(count)
    }
    pub fn first_heading(&self, id: PeriodId) -> String {
        self.first_heading.get(period_key(id)).cloned().unwrap_or_default()
    }
    pub fn album_heading(&self, id: PeriodId) -> String {
        self.album_heading.get(period_key(id)).cloned().unwrap_or_default()
    }
    /// `↑ 12% vs yesterday` (cards.change).
    pub fn change(&self, change: i64, comparison: &str) -> String {
        let said = if change >= 0 { &self.change_up } else { &self.change_down };
        crate::words::put(said, &[("n", &change.abs().to_string()), ("comparison", comparison)])
    }
    pub fn plays(&self, count: i64) -> String {
        self.plays.say(count)
    }
    pub fn minutes_word(&self, count: i64) -> String {
        self.minutes_word.say(count)
    }
    pub fn minutes_short(&self, count: i64) -> String {
        self.minutes_short.say(count)
    }
    pub fn minutes(&self, count: i64) -> String {
        self.minutes.say(count)
    }
    pub fn per_day(&self, amount: &str) -> String {
        crate::words::put(&self.per_day, &[("amount", amount)])
    }
    pub fn total(&self, amount: &str) -> String {
        crate::words::put(&self.total, &[("amount", amount)])
    }
    pub fn tapes_count(&self, heard: i64, finished: i64) -> String {
        self.tapes_count.say2(heard, finished)
    }
    pub fn episodes(&self, count: i64) -> String {
        self.episodes.say(count)
    }
    pub fn progress_in(&self, share: &str) -> String {
        crate::words::put(&self.progress_in, &[("share", share)])
    }
    pub fn and_more(&self, names: &str) -> String {
        crate::words::put(&self.and_more, &[("names", names)])
    }
    pub fn ended_with(&self, title: &str, date: &str) -> String {
        crate::words::put(&self.ended_with, &[("title", title), ("date", date)])
    }
    pub fn obsession_line(&self, date: &str, count: i64) -> String {
        crate::words::put(&self.obsession_line.say(count), &[("date", date)])
    }
    pub fn new_faces_word(&self, count: i64) -> String {
        self.new_faces_word.say(count)
    }
    pub fn biggest_month(&self, month: &str, amount: &str) -> String {
        crate::words::put(&self.biggest_month, &[("month", month), ("amount", amount)])
    }
    pub fn most_in(&self, month: &str) -> String {
        crate::words::put(&self.most_in, &[("month", month)])
    }
    pub fn listener(&self, kind: &str) -> Kind {
        self.listeners.get(kind).cloned().unwrap_or(Kind { name: kind.into(), line: String::new() })
    }
    pub fn listener_chip(&self, measure: &str, share: &str) -> String {
        crate::words::put(self.listener_chips.get(measure).map_or("{share}", String::as_str), &[("share", share)])
    }
    /// A day as running text says it, without its weekday: `14 March` (chart.date); [month]
    /// from nought.
    pub fn date(&self, month: usize, day: i32) -> String {
        crate::words::put(&self.date[month % 12], &[("d", &day.to_string())])
    }
    /// A month alone in running text: `July` (chart.monthName).
    pub fn month_name(&self, month: usize) -> String {
        self.month_name[month % 12].clone()
    }
    /// What a card owes its photographs (cards.photos): [count] of them, by [names] where Commons
    /// names anybody, under [licences].
    pub fn photos(&self, count: i64, names: Option<&str>, licences: &str) -> String {
        match names {
            Some(names) => crate::words::put(&self.photos_named.say(count), &[("names", names), ("licences", licences)]),
            None => crate::words::put(&self.photos_unnamed.say(count), &[("licences", licences)]),
        }
    }
    /// One of the words of the recap's choices, by the phone's name for it (`backdropNote`).
    pub fn choice(&self, key: &str) -> String {
        self.customize.get(key).cloned().unwrap_or_default()
    }
    /// `Card 3 of 12` (viewer.which).
    pub fn which(&self, at: i64, of: i64) -> String {
        self.which.say2(at, of)
    }
}

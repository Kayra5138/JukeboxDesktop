//! What Stats says, in the language in use: the phone's own words (its i18n/<id>/stats.ts and
//! format.ts, the words' `stats`, src/words). Each is the phone's line of the same name; those
//! made from a date are the phone's own at each month and weekday, `{d}` and `{y}` where the
//! day and the year go, and those from a count are said as the language says one.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use super::clock::Fields;
use super::period::{PeriodId, Which};
use crate::words::{Counted, format};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    labels: HashMap<String, String>,
    which: HashMap<String, HashMap<String, String>>,
    all_time: String,
    month_of: Vec<String>,
    versus: HashMap<String, HashMap<String, String>>,
    pub figures: Figures,
    days: Counted,
    /// A day in full, by month and then weekday (Monday first).
    day: Vec<Vec<String>>,
    month: Vec<String>,
    pub screen: Screen,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Figures {
    pub plays: String,
    pub tracks: String,
    pub artists: String,
    pub finished: String,
    pub a_day: String,
    pub peak_hour: String,
    pub streak: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub empty_title: String,
    pub empty_body: String,
    pub nothing_yet: String,
    pub time: String,
    pub plays: String,
    plays_count: Counted,
    was: String,
    change_up: String,
    change_down: String,
    against: String,
    pub lists: Lists,
    pub look_up_for_genres: String,
    pub nothing_in_period: String,
}

#[derive(Deserialize)]
pub struct Lists {
    pub tracks: String,
    pub artists: String,
    pub genres: String,
}

/// Stats' words in the language in use.
pub fn words() -> Arc<Words> {
    crate::words::part("stats")
}

/// The names the periods go by, as `stats:period` writes them.
fn key(id: PeriodId) -> &'static str {
    match id {
        PeriodId::Day => "day",
        PeriodId::Week => "week",
        PeriodId::Month => "month",
        PeriodId::Year => "year",
        PeriodId::All => "all",
    }
}

fn which_key(which: Which) -> &'static str {
    match which {
        Which::Last => "last",
        Which::This => "this",
        Which::Rolling => "rolling",
    }
}

/// `format.weekdaysShort`, Monday first.
pub fn weekday_short(day: usize) -> String {
    format::now_format().weekday_short(day).to_string()
}

/// `format.monthsShort`.
pub fn month_short(month: usize) -> String {
    format::now_format().month_short(month).to_string()
}

/// `stats.period.labels`, in the order the periods are offered.
pub fn period_labels() -> [String; 5] {
    let words = words();
    [PeriodId::Day, PeriodId::Week, PeriodId::Month, PeriodId::Year, PeriodId::All]
        .map(|id| words.labels.get(key(id)).cloned().unwrap_or_default())
}

/// `stats.period.allTime`.
pub fn all_time() -> String {
    words().all_time.clone()
}

/// `stats.period.which`: a period's three readings, as they are chosen between and as the
/// title of a day and a week. All time has none of its own and reads as the year's rolling one.
pub fn which(id: PeriodId, which: Which) -> String {
    let (id, which) = if id == PeriodId::All { (PeriodId::Year, Which::Rolling) } else { (id, which) };
    words().which.get(key(id)).and_then(|by| by.get(which_key(which))).cloned().unwrap_or_default()
}

/// `stats.period.monthOf`: a month as a title, `Sep 2026`.
pub fn month_of(date: Fields) -> String {
    words().month_of[date.month as usize % 12].replace("{y}", &date.year.to_string())
}

/// `stats.period.versus`: what a total is compared against; nothing for all time.
pub fn versus(id: PeriodId, which: Which) -> String {
    words().versus.get(key(id)).and_then(|by| by.get(which_key(which))).cloned().unwrap_or_default()
}

/// `stats.duration` (formatDuration's parts): `45s`, `42m`, `4h`, `4h 12m`.
pub fn seconds(n: i64) -> String {
    crate::words::library().duration.seconds.say(n)
}
pub fn minutes(n: i64) -> String {
    crate::words::library().duration.minutes.say(n)
}
pub fn hours(n: i64) -> String {
    crate::words::library().duration.hours.say(n)
}
pub fn hours_minutes(hours: i64, minutes: i64) -> String {
    crate::words::library().duration.hours_minutes.say2(hours, minutes)
}

/// `stats.figures.days`.
pub fn days(count: i64) -> String {
    words().days.say(count)
}

/// `stats.chart.day`: a column that is a day, `Thursday 24 September`.
pub fn chart_day(date: Fields) -> String {
    let weekday = ((date.weekday + 6) % 7) as usize;
    words().day[date.month as usize % 12][weekday].replace("{d}", &date.day.to_string())
}

/// `stats.chart.month`: a column that is a month, `September 2026`.
pub fn chart_month(date: Fields) -> String {
    words().month[date.month as usize % 12].replace("{y}", &date.year.to_string())
}

/// `stats.screen.playsCount`.
pub fn plays_count(count: i64) -> String {
    words().screen.plays_count.say(count)
}

/// `stats.screen.was`.
pub fn was(before: &str) -> String {
    words().screen.was.replace("{before}", before)
}

/// `↑ 12%`, the half of the comparison that is coloured (changeFigure).
pub fn change_figure(change: i64) -> String {
    let words = words();
    let said = if change >= 0 { &words.screen.change_up } else { &words.screen.change_down };
    said.replace("{n}", &change.abs().to_string())
}

/// The half that is not: [comparison] is `versus`, [before] the earlier figure (against).
pub fn against(comparison: &str, before: Option<&str>) -> String {
    match before {
        Some(before) => words().screen.against.replace("{comparison}", comparison).replace("{before}", before),
        None => comparison.to_string(),
    }
}

/// `format.number`: a whole number, `12,345`.
pub fn number(value: f64) -> String {
    format::number(value)
}

/// `format.percent`.
pub fn percent(value: f64) -> String {
    format::percent(value)
}

/// `format.upper`: capitals, for the small headings over a section.
pub fn upper(line: &str) -> String {
    format::upper(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_as_the_phone_does() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(999.0), "999");
        assert_eq!(number(1234.0), "1,234");
        assert_eq!(number(1234567.5), "1,234,568");
        assert_eq!(number(-12345.0), "-12,345");
        assert_eq!(percent(56.0), "56%");
    }

    /// A day and a month said as each language says them, from the phone's own lines.
    #[test]
    fn says_a_day_as_each_language_does() {
        let date = Fields { year: 2026, month: 8, day: 24, hour: 12, minute: 0, second: 0, milli: 0, weekday: 4 };
        assert_eq!(chart_day(date), "Thursday 24 September");
        assert_eq!(chart_month(date), "September 2026");
        assert_eq!(month_of(date), "Sep 2026");
        crate::words::speak(crate::words::place_of("ru").unwrap());
        assert_eq!(chart_day(Fields { day: 3, ..date }), "Четверг, 3 сентября");
        assert_eq!(days(3), "3 дня");
        assert_eq!(number(1234.0), "1\u{A0}234");
        crate::words::speak(0);
    }
}

//! How each language writes a number, a share, a date and a heading in capitals: the phone's
//! `format` of each language (src/lib/i18n/<id>/format.ts) and the pieces they are written
//! with (write.ts: `grouped`, `fixed`, `pad2`). The phone writes these by hand rather than ask
//! Intl, whose answers on its engine depend on the phone's own locale data, and so does the
//! desktop, rather than ask the system: the language is the one chosen in the app. The months'
//! and weekdays' short names are the phone's own, read from its table (`format`); the tests
//! hold every language's writing to the phone's own outputs (data/words/languages.json).

use std::sync::Arc;

use serde::Deserialize;

use super::{now, part_in};

/// The narrow no-break space, French's and German's before a % (U+202F).
const NNBSP: &str = "\u{202F}";
/// The no-break space Russian groups thousands with (U+00A0).
const NBSP: &str = "\u{A0}";

/// What each language's format.ts says, as data.
struct Writing {
    /// Between groups of three figures.
    group: &'static str,
    /// Before the decimals.
    point: &'static str,
    /// Around a share: before the figure and after it.
    percent: (&'static str, &'static str),
    /// A whole part of four figures is left unbroken (Spanish, as the RAE has it).
    four_unbroken: bool,
    /// The date year first (`2026/09/23`) rather than day first, and what parts it.
    year_first: bool,
    date_mark: char,
    upper: Upper,
}

/// How a language raises a heading to capitals (`format.upper`).
#[derive(Clone, Copy)]
enum Upper {
    /// The plain capitals of every letter.
    Plain,
    /// Turkish: i to İ and ı to I first.
    Turkish,
    /// German: ß to SS first.
    German,
    /// Japanese: left as written.
    Unchanged,
}

fn writing(id: &str) -> Writing {
    let w = |group, point, percent, year_first, date_mark, upper| Writing {
        group,
        point,
        percent,
        four_unbroken: false,
        year_first,
        date_mark,
        upper,
    };
    match id {
        "tr" => w(".", ",", ("%", ""), false, '.', Upper::Turkish),
        "de" => w(".", ",", ("", "\u{202F}%"), false, '.', Upper::German),
        "es" => Writing { four_unbroken: true, ..w(".", ",", ("", "\u{A0}%"), false, '/', Upper::Plain) },
        "fr" => w(NNBSP, ",", ("", "\u{202F}%"), false, '/', Upper::Plain),
        "it" | "pt-BR" => w(".", ",", ("", "%"), false, '/', Upper::Plain),
        "ru" => w(NBSP, ",", ("", "%"), false, '.', Upper::Plain),
        "ja" => w(",", ".", ("", "%"), true, '/', Upper::Unchanged),
        "zh-Hans" => w(",", ".", ("", "%"), true, '/', Upper::Plain),
        _ => w(",", ".", ("", "%"), false, '/', Upper::Plain),
    }
}

/// JavaScript's Math.round: halves up, toward positive infinity.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1. } else { floor }
}

/// The figures of a whole number with [group] between each three (write.ts's regex).
fn grouped_digits(digits: &str, group: &str) -> String {
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push_str(group);
        }
        out.push(digit);
    }
    out
}

/// JavaScript's toFixed for [value] ≥ 0: the exact value rounded to [places], a tie going to
/// the larger, where Rust's own formatting takes a tie to the even.
fn to_fixed(value: f64, places: usize) -> String {
    // The exact decimal expansion, far enough that what follows the place rounded at decides.
    let exact = format!("{:.*}", places + 40, value);
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(places)).map(|b| b - b'0').collect();
    let rest = &fraction[places.min(fraction.len())..];
    if rest.as_bytes().first().is_some_and(|&d| d >= b'5') {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, 1);
                break;
            }
            at -= 1;
            if digits[at] == 9 {
                digits[at] = 0;
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    let split = text.len() - places;
    if places == 0 { text } else { format!("{}.{}", &text[..split], &text[split..]) }
}

/// A language's way of writing numbers and dates.
pub struct Format {
    writing: Writing,
    names: Arc<Names>,
}

/// The short names of the months and the weekdays, as the language's table has them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Names {
    pub months_short: Vec<String>,
    pub weekdays_short: Vec<String>,
}

/// The language in use's way of writing.
pub fn now_format() -> Format {
    of(now())
}

/// The way of writing of the language at [place].
pub fn of(place: usize) -> Format {
    Format { writing: writing(super::TABLES[place].0), names: part_in(place, "format") }
}

impl Format {
    /// `format.number`: a whole number, its thousands marked off.
    pub fn number(&self, value: f64) -> String {
        let rounded = js_round(value);
        let digits = format!("{}", rounded.abs());
        let whole = self.whole(&digits);
        if rounded < 0. { format!("-{whole}") } else { whole }
    }

    fn whole(&self, digits: &str) -> String {
        if self.writing.four_unbroken && digits.len() <= 4 {
            return digits.to_string();
        }
        grouped_digits(digits, self.writing.group)
    }

    /// `format.decimal`: [places] decimals (the phone's default is one).
    pub fn decimal(&self, value: f64, places: usize) -> String {
        let written = to_fixed(value.abs(), places);
        let (whole, fraction) = written.split_once('.').map_or((written.as_str(), None), |(w, f)| (w, Some(f)));
        let negative = value < 0. && written.chars().any(|c| c.is_ascii_digit() && c != '0');
        let sign = if negative { "-" } else { "" };
        let whole = self.whole(whole);
        match fraction {
            Some(fraction) => format!("{sign}{whole}{}{fraction}", self.writing.point),
            None => format!("{sign}{whole}"),
        }
    }

    /// `format.percent`: a share of a hundred, `42%`, `%42`, `42 %`.
    pub fn percent(&self, value: f64) -> String {
        let (before, after) = self.writing.percent;
        format!("{before}{}{after}", self.number(value))
    }

    /// `format.date`, from the day, month (1–12) and year.
    pub fn date(&self, year: i32, month: u32, day: u32) -> String {
        let mark = self.writing.date_mark;
        if self.writing.year_first {
            format!("{year}{mark}{month:02}{mark}{day:02}")
        } else {
            format!("{day:02}{mark}{month:02}{mark}{year}")
        }
    }

    /// `format.dateTime`: the date with the time of day on the 24-hour clock.
    pub fn date_time(&self, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> String {
        format!("{} {hour:02}:{minute:02}", self.date(year, month, day))
    }

    /// `format.upper`: capitals, for the small headings over a section.
    pub fn upper(&self, line: &str) -> String {
        match self.writing.upper {
            Upper::Plain => line.to_uppercase(),
            Upper::Turkish => line.replace('i', "İ").replace('ı', "I").to_uppercase(),
            Upper::German => line.replace('ß', "SS").to_uppercase(),
            Upper::Unchanged => line.to_string(),
        }
    }

    /// `format.monthsShort`, January first.
    pub fn month_short(&self, month: usize) -> &str {
        &self.names.months_short[month % 12]
    }

    /// `format.weekdaysShort`, Monday first.
    pub fn weekday_short(&self, day: usize) -> &str {
        &self.names.weekdays_short[day % 7]
    }
}

/// `format.number` in the language in use.
pub fn number(value: f64) -> String {
    now_format().number(value)
}

/// `format.decimal` in the language in use.
pub fn decimal(value: f64, places: usize) -> String {
    now_format().decimal(value, places)
}

/// `format.percent` in the language in use.
pub fn percent(value: f64) -> String {
    now_format().percent(value)
}

/// A moment as the app writes it, in the system's zone: 23/09/2026 14:05 (format.dateTime of a
/// Date made from [at], in milliseconds).
pub fn date_time_at(at: i64) -> String {
    let f = crate::stats::clock::Calendar::here().fields(at);
    now_format().date_time(f.year, f.month as u32 + 1, f.day as u32, f.hour as u32, f.minute as u32)
}

/// A day as the app writes it, in the system's zone: 23/09/2026 (format.date of a Date made from
/// [at], in milliseconds).
pub fn date_at(at: i64) -> String {
    let f = crate::stats::clock::Calendar::here().fields(at);
    now_format().date(f.year, f.month as u32 + 1, f.day as u32)
}

/// `format.upper` in the language in use.
pub fn upper(line: &str) -> String {
    now_format().upper(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Samples {
        samples: Vec<Sample>,
    }

    #[derive(Deserialize)]
    struct Sample {
        id: String,
        number: Vec<(f64, String)>,
        decimal: Vec<(f64, usize, String)>,
        percent: Vec<(f64, String)>,
        date: Vec<([u32; 5], String, String)>,
        upper: Vec<(String, String)>,
    }

    #[test]
    fn writes_as_the_phone_writes_in_every_language() {
        let samples: Samples = serde_json::from_str(super::super::LANGUAGES).unwrap();
        assert_eq!(samples.samples.len(), super::super::TABLES.len());
        for sample in &samples.samples {
            let place = super::super::place_of(&sample.id).unwrap();
            let format = of(place);
            for (value, phone) in &sample.number {
                assert_eq!(&format.number(*value), phone, "{}: number({value})", sample.id);
            }
            for (value, places, phone) in &sample.decimal {
                assert_eq!(&format.decimal(*value, *places), phone, "{}: decimal({value}, {places})", sample.id);
            }
            for (value, phone) in &sample.percent {
                assert_eq!(&format.percent(*value), phone, "{}: percent({value})", sample.id);
            }
            for ([year, month, day, hour, minute], date, date_time) in &sample.date {
                assert_eq!(&format.date(*year as i32, *month, *day), date, "{}: date", sample.id);
                assert_eq!(&format.date_time(*year as i32, *month, *day, *hour, *minute), date_time, "{}", sample.id);
            }
            for (line, phone) in &sample.upper {
                assert_eq!(&format.upper(line), phone, "{}: upper({line})", sample.id);
            }
            assert_eq!(format.names.months_short.len(), 12);
            assert_eq!(format.names.weekdays_short.len(), 7);
        }
    }

    #[test]
    fn rounds_a_tie_up_as_javascript_does() {
        assert_eq!(to_fixed(1.25, 1), "1.3");
        assert_eq!(to_fixed(0.35, 1), "0.3");
        assert_eq!(to_fixed(9.96, 1), "10.0");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(0., 2), "0.00");
    }
}

//! A line with a count in it, as each language says it: `1 song`, `2 songs`; `1 трек`, `2 трека`,
//! `5 треков`; `0 titre`. The phone's tables hold functions that choose the wording from the count
//! with the language's own chooser (`oneOrMany` in write.ts, French's `one` in fr/grammar.ts,
//! Russian's `plural` in ru/plural.ts; Turkish, Japanese and Chinese have one wording); the
//! export asks each at the counts that tell the wordings apart, with `{n}` (and `{m}` for a
//! second count) where the figure went, and the desktop chooses among those with the same
//! chooser, ported here. The tests hold every counted line of every language to the phone's own
//! answer at every count asked.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{format, now, TABLES};

/// Which wording a count takes in a language: the phone's choosers, as the forms they tell
/// apart. One where it says one thing, few for Russian's 2–4, many for the rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    One,
    Few,
    Many,
}

/// The form [count] takes in the language at [place].
pub fn form_in(place: usize, count: f64) -> Form {
    match TABLES[place].0 {
        // oneOrMany: one only for exactly one.
        "en" | "de" | "es" | "it" | "pt-BR" => {
            if count == 1. {
                Form::One
            } else {
                Form::Many
            }
        }
        // French's one: nought and one take the singular.
        "fr" => {
            if count.abs() < 2. {
                Form::One
            } else {
                Form::Many
            }
        }
        // Russian's plural: by the last one or two digits; a fraction takes the few.
        "ru" => {
            if count.fract() != 0. {
                return Form::Few;
            }
            let n = count.abs() as u64;
            let (last, last_two) = (n % 10, n % 100);
            if last == 1 && last_two != 11 {
                Form::One
            } else if (2..=4).contains(&last) && !(12..=14).contains(&last_two) {
                Form::Few
            } else {
                Form::Many
            }
        }
        // Turkish, Japanese, Chinese: a noun does not change after a number.
        _ => Form::Many,
    }
}

/// A counted line: the phone's answers at the counts asked, keyed by them (`"2"`, `"2 5"`).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(transparent)]
pub struct Counted {
    asked: BTreeMap<String, String>,
}

impl Counted {
    /// The line for [count], its figure written as the language writes a number.
    pub fn say(&self, count: i64) -> String {
        self.say_in(now(), &[count])
    }

    /// The line for two counts, `{n}` the first and `{m}` the second.
    pub fn say2(&self, count: i64, other: i64) -> String {
        self.say_in(now(), &[count, other])
    }

    /// The line for [counts] in the language at [place].
    pub fn say_in(&self, place: usize, counts: &[i64]) -> String {
        let template = self.template_in(place, counts);
        fill(template, &format::of(place), counts)
    }

    /// The wording for [counts]: the phone's own where it was asked at these counts, and
    /// otherwise that of counts taking the same forms, where each count either has its figure
    /// in the line or is the one asked (a book's `5 parts` with nothing new, `One part`).
    fn template_in(&self, place: usize, counts: &[i64]) -> &str {
        let forms: Vec<Form> = counts.iter().map(|&n| form_in(place, n as f64)).collect();
        let usable = |asked: &[i64], line: &str| {
            asked.len() == counts.len()
                && asked.iter().zip(counts).enumerate().all(|(at, (a, b))| a == b || has_slot(line, at))
                && asked.iter().map(|&n| form_in(place, n as f64)).eq(forms.iter().copied())
        };
        let alike = |asked: &[i64]| alike(asked, counts);
        let exact = self.parsed().find(|(asked, _)| asked == counts);
        exact
            .or_else(|| self.parsed().find(|(asked, line)| alike(asked) && usable(asked, line)))
            .or_else(|| self.parsed().find(|(asked, line)| usable(asked, line)))
            .or_else(|| self.parsed().last())
            .map_or("", |(_, line)| line)
    }

    fn parsed(&self) -> impl Iterator<Item = (Vec<i64>, &str)> {
        let mut asked: Vec<(Vec<i64>, &str)> = self
            .asked
            .iter()
            .map(|(key, line)| (key.split(' ').filter_map(|n| n.parse().ok()).collect(), line.as_str()))
            .collect();
        asked.sort_by(|a, b| a.0.cmp(&b.0));
        asked.into_iter()
    }

    /// Every count asked and the phone's answer there, for the tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn asked(&self) -> Vec<(Vec<i64>, String)> {
        self.parsed().map(|(counts, line)| (counts, line.to_string())).collect()
    }
}

/// [template] with the counts' figures in it: `{n}` and `{m}` as the language writes a number,
/// `{n#}` and `{m#}` as JavaScript writes one (no thousands marked: the phone's line put the
/// count in as it is), `{nn}` and `{mm}` padded to two places (French's `2 h 05`).
fn fill(template: &str, format: &format::Format, counts: &[i64]) -> String {
    let mut out = template.to_string();
    for (count, name) in counts.iter().zip(["n", "m"]) {
        out = out
            .replace(&format!("{{{name}{name}}}"), &format!("{count:02}"))
            .replace(&format!("{{{name}#}}"), &count.to_string())
            .replace(&format!("{{{name}}}"), &format.number(*count as f64));
    }
    out
}

/// Whether [a] and [b] are counts a line may tell apart beyond their forms: a nought can be
/// worded apart while in figures (French's `0 titre` beside `1 titre`), one alone beside the
/// others of its form (Russian's `1 тег. Сохрани…` beside `21 тег. Расставь…`), a figure
/// padded to two places shows it only below ten, and one written with or without its thousands
/// marked shows which only from a thousand. Counts alike in these are tried first.
fn alike(a: &[i64], b: &[i64]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            (*a == 0) == (*b == 0) && (*a == 1) == (*b == 1) && (a.abs() < 10) == (b.abs() < 10) && (a.abs() < 1000) == (b.abs() < 1000)
        })
}

/// Whether [line] has the figure of the count at [at] in it, plain or padded.
fn has_slot(line: &str, at: usize) -> bool {
    let name = if at == 0 { "n" } else { "m" };
    [format!("{{{name}}}"), format!("{{{name}#}}"), format!("{{{name}{name}}}")].iter().any(|slot| line.contains(slot.as_str()))
}

/// Whether [line] has every count's figure in it rather than words in their place.
#[cfg(test)]
fn in_figures(line: &str, counts: usize) -> bool {
    (0..counts.min(2)).all(|at| has_slot(line, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_as_each_language_does() {
        let ru = super::super::place_of("ru").unwrap();
        let forms: Vec<Form> = [1., 2., 5., 11., 12., 21., 22., 25., 111., 0., 2.5].iter().map(|&n| form_in(ru, n)).collect();
        use Form::*;
        assert_eq!(forms, [One, Few, Many, Many, Many, One, Few, Many, Many, Many, Few]);
        let fr = super::super::place_of("fr").unwrap();
        assert_eq!([0., 1., 2.].map(|n| form_in(fr, n)), [One, One, Many]);
        assert_eq!([0., 1., 2.].map(|n| form_in(0, n)), [Many, One, Many]);
    }

    /// Every counted line of every part of every language, said at each count the phone was
    /// asked at, as the phone said it; and said at those counts through the forms alone, as
    /// it is at every other count.
    #[test]
    fn every_counted_line_is_the_phones() {
        let mut checked = 0;
        for place in 0..TABLES.len() {
            let table: serde_json::Value = serde_json::from_str(TABLES[place].1).unwrap();
            let mut found = Vec::new();
            counted_in(&table, String::new(), &mut found);
            for (at, counted) in found {
                for (counts, phone) in counted.asked() {
                    let written = fill(&phone, &format::of(place), &counts);
                    assert_eq!(counted.say_in(place, &counts), written, "{}{at} at {counts:?}", TABLES[place].0);
                    // The same line from the forms alone, as a count never asked would get it.
                    if in_figures(&phone, counts.len()) {
                        let mut alone = counted.clone();
                        alone.asked.remove(&counts.iter().map(i64::to_string).collect::<Vec<_>>().join(" "));
                        // Only where another count asked takes the same forms: a form asked at one
                        // count alone (English's one) has nothing else to be said from.
                        let forms = |asked: &[i64]| asked.iter().map(|&n| form_in(place, n as f64)).collect::<Vec<_>>();
                        let others = alone
                            .parsed()
                            .any(|(asked, line)| forms(&asked) == forms(&counts) && alike(&asked, &counts) && in_figures(line, counts.len()));
                        if others {
                            assert_eq!(alone.say_in(place, &counts), written, "{}{at} from its forms at {counts:?}", TABLES[place].0);
                        }
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 0);
    }

    /// The counted lines in a table: objects whose every key is a count.
    fn counted_in(value: &serde_json::Value, at: String, out: &mut Vec<(String, Counted)>) {
        match value {
            serde_json::Value::Object(map) => {
                let counted = !map.is_empty()
                    && map.keys().all(|k| k.split(' ').all(|n| n.parse::<i64>().is_ok()))
                    && map.values().all(serde_json::Value::is_string);
                if counted {
                    out.push((at, serde_json::from_value(value.clone()).unwrap()));
                } else {
                    for (key, inner) in map {
                        counted_in(inner, format!("{at}.{key}"), out);
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for (i, inner) in items.iter().enumerate() {
                    counted_in(inner, format!("{at}[{i}]"), out);
                }
            }
            _ => {}
        }
    }
}

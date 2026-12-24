//! JavaScript's own ways with numbers, strings and truth, where Discover's answers depend on them.
//! The phone's lists are made by arithmetic and orderings that a port has to reproduce to the
//! song: `Math.max` lets a NaN through where Rust's `max` drops it, `<` compares strings by their
//! UTF-16 code units, `String(number)` writes a whole number without a point, and anything can be
//! asked whether it is truthy. Kept here so that each file reads as the phone's does.

use std::cmp::Ordering;

use serde::{Deserialize, Deserializer, Serializer};
use serde_json::Value;

/// `Math.max` of two numbers: NaN where either is, as JavaScript has it.
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// `Math.min` of two numbers, NaN where either is.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

/// `Math.max(0, ...values)`: nought for none, NaN where any is.
pub fn max_from_zero(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0., max)
}

/// Two strings in the order JavaScript's `<` and a plain `sort()` put them: by UTF-16 code units,
/// which differs from Rust's by bytes only past the Basic Multilingual Plane. The phone's
/// tie-break `left < right ? -1 : 1` is this in a stable sort: equal strings stay where they
/// were, as they do in V8's.
pub fn order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A comparator's number as an ordering: `right - left` and the like, NaN as equal (V8 reads a
/// NaN answer as nought).
pub fn by_difference(difference: f64) -> Ordering {
    if difference < 0. {
        Ordering::Less
    } else if difference > 0. {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// A number as JavaScript's String() writes it: `7`, not `7.0`; `1e+21`; `1e-7`; `NaN`.
pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0. { "Infinity".into() } else { "-Infinity".into() };
    }
    if n == 0. {
        return "0".into();
    }
    let size = n.abs();
    if (1e-6..1e21).contains(&size) {
        // Rust's Display writes the shortest digits that read back, never with an exponent.
        return format!("{n}");
    }
    let written = format!("{n:e}");
    match written.split_once('e') {
        Some((digits, power)) if !power.starts_with('-') => format!("{digits}e+{power}"),
        _ => written,
    }
}

/// Whether JavaScript takes [value] for true: everything but null, false, nought, NaN and the
/// empty string.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0. && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// [value] if it is a string with something in it (`video.discoveryTitle?.trim() || …`): the
/// field as the phone reads a string, absent where it is not one.
pub fn text(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

/// A number as JavaScript writes it into JSON, for serde: a whole one without a point, so that
/// what the desktop writes into the shared database reads as the phone's would.
pub fn write_number<S: Serializer>(n: &f64, to: S) -> Result<S::Ok, S::Error> {
    if n.fract() == 0. && n.abs() < 9_007_199_254_740_992. {
        to.serialize_i64(*n as i64)
    } else {
        to.serialize_f64(*n)
    }
}

/// The same for a number that may be null.
pub fn write_maybe_number<S: Serializer>(n: &Option<f64>, to: S) -> Result<S::Ok, S::Error> {
    match n {
        Some(n) => write_number(n, to),
        None => to.serialize_none(),
    }
}

/// The same for a field that may be absent, null or a number (`durationSec?: number | null`):
/// written only where it was there, null where it was null.
pub fn write_present_number<S: Serializer>(n: &Option<Option<f64>>, to: S) -> Result<S::Ok, S::Error> {
    match n {
        Some(inner) => write_maybe_number(inner, to),
        None => to.serialize_none(),
    }
}

/// For serde: a field that was there, null or not, as `Some`; absent is the field's default,
/// `None`. So `durationSec: null` and no `durationSec` at all stay two things, as they are in
/// the phone's JSON.
pub fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<Option<T>>, D::Error> {
    Ok(Some(Option::deserialize(from)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_as_javascript_does() {
        for (n, said) in [
            (7., "7"),
            (-0., "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (123456789012., "123456789012"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(number_text(n), said);
        }
    }

    #[test]
    fn lets_a_nan_through_as_math_max_does() {
        assert!(max_from_zero([1., f64::NAN, 2.]).is_nan());
        assert_eq!(max_from_zero([]), 0.);
        assert_eq!(max_from_zero([-3.]), 0.);
    }
}

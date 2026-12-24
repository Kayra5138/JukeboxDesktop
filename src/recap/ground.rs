//! What a recap card is drawn on, under its writing: the phone's src/lib/stats/ground.ts. The
//! card's colours as a gradient; over it the grooves of a record, the period as a sound wave,
//! large shapes or a halftone screen (drawn by `draw::ground`, the phone's GroundView.kt); the
//! period as stripes, one band to a week; or the cover out of focus. The cards with a ground of
//! their own keep it whatever is chosen (`has_own_ground`). Every colour laid under the writing
//! goes through the cards' one rule (`legible_stop`).

use chrono::TimeZone;

use super::colour::mix;
use super::palette::{Stops, legible_stop};
use super::report::{Body, Card};
use crate::stats::clock::Calendar;
use crate::stats::period::{Listen, PeriodId, Range};

/// Whether [card] is drawn on a ground of its own (hasOwnGround): the opening's wall, the songs'
/// leader as a poster, the bright fields of the figures and the last card.
pub fn has_own_ground(card: &Card) -> bool {
    matches!(card.body, Body::Opening { .. } | Body::Numbers { .. } | Body::Closing { .. } | Body::Ranking { of: "tracks", .. })
}

/// How far the busiest stripe goes from the card's darkest colour to its middle one.
const STRIPE_REACH: f64 = 0.75;

/// How wide a stripe is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stripe {
    Hour,
    Day,
    Week,
    Month,
}

#[cfg(any(test, feature = "testing"))]
impl Stripe {
    pub fn id(self) -> &'static str {
        match self {
            Stripe::Hour => "hour",
            Stripe::Day => "day",
            Stripe::Week => "week",
            Stripe::Month => "month",
        }
    }
}

/// How wide each stripe of [period] is (stripeOf): a week of a year, a day of a week or a
/// month, an hour of a day, a month of all time.
pub fn stripe_of(period: PeriodId) -> Stripe {
    match period {
        PeriodId::Day => Stripe::Hour,
        PeriodId::Week | PeriodId::Month => Stripe::Day,
        PeriodId::Year => Stripe::Week,
        PeriodId::All => Stripe::Month,
    }
}

/// Where the stripe holding [at] begins, on the calendar (stripeStart).
fn stripe_start<Z: TimeZone>(calendar: &Calendar<Z>, at: i64, stripe: Stripe) -> i64 {
    let f = calendar.fields(at);
    match stripe {
        Stripe::Month => calendar.make(f.year, f.month, 1, 0, 0, 0, 0),
        Stripe::Hour => calendar.with(at, |f| (f.minute, f.second, f.milli) = (0, 0, 0)),
        Stripe::Day | Stripe::Week => {
            // As `Date`'s setters do it, one after another: the minutes, then the hour.
            let hour = calendar.with(at, |f| (f.minute, f.second, f.milli) = (0, 0, 0));
            let midnight = calendar.with(hour, |f| f.hour = 0);
            if stripe == Stripe::Day {
                return midnight;
            }
            // A week from its Monday, as the statistics count one.
            let weekday = calendar.fields(midnight).weekday;
            calendar.with(midnight, |f| f.day -= (weekday + 6) % 7)
        }
    }
}

/// The stripe after the one beginning at [from], moved on the calendar (nextStripe).
fn next_stripe<Z: TimeZone>(calendar: &Calendar<Z>, from: i64, stripe: Stripe) -> i64 {
    calendar.with(from, |f| match stripe {
        Stripe::Hour => f.hour += 1,
        Stripe::Day => f.day += 1,
        Stripe::Week => f.day += 7,
        Stripe::Month => f.month += 1,
    })
}

/// The seconds listened in each stripe of [range], first to last, up to the one [now] is in
/// (listeningStripes). All time begins with the first listen. Empty where nothing was heard.
pub fn listening_stripes<Z: TimeZone>(calendar: &Calendar<Z>, listens: &[Listen], range: Range, stripe: Stripe, now: i64) -> Vec<f64> {
    if listens.is_empty() {
        return Vec::new();
    }
    let first = listens.iter().map(|listen| listen.at).min().unwrap_or(0);
    let since = if range.since > 0 { range.since } else { first };
    let end = range.until.min(now + 1);
    let mut starts = Vec::new();
    let mut at = stripe_start(calendar, since, stripe);
    while at < end {
        starts.push(at);
        at = next_stripe(calendar, at, stripe);
    }
    if starts.is_empty() {
        return Vec::new();
    }
    let mut seconds = vec![0.0; starts.len()];
    for listen in listens {
        if listen.at < starts[0] || listen.at >= end {
            continue;
        }
        // The last stripe that begins at or before it.
        let low = starts.partition_point(|&start| start <= listen.at) - 1;
        seconds[low] += listen.seconds.max(0.0);
    }
    seconds
}

/// The colour of each stripe (stripeColours): from the card's darkest colour for a stripe
/// nothing was heard in towards its middle one for the busiest, as the square root of the share.
pub fn stripe_colours(seconds: &[f64], stops: &Stops) -> Vec<String> {
    let most = seconds.iter().copied().fold(0.0, f64::max);
    seconds
        .iter()
        .map(|&each| {
            let share = if most > 0.0 { (each.max(0.0) / most).sqrt() } else { 0.0 };
            legible_stop(&mix(&stops[0], &stops[1], STRIPE_REACH * share))
        })
        .collect()
}

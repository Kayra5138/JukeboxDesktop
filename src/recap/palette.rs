//! The colours the recap's cards are drawn in, and the rule that keeps their writing readable:
//! the phone's src/lib/stats/cardPalette.ts. Every word on a card is white, or white let partly
//! through (`CARD_SOFT_ALPHA`), and both have to be read on every colour a card's gradient
//! passes through; measured against the three stops alone, since between two stops a gradient
//! is never lighter than the lighter of them.

use super::colour::{contrast, from_lch, mix, to_lch};

/// A card's three colours, darkest first, each one white writing reads on.
pub type Stops = [String; 3];

/// How strongly the quieter lines of a card are written: white, this much of the way over it.
pub const CARD_SOFT_ALPHA: f64 = 0.85;

/// What every word on a card has to clear against every stop: WCAG's AA, for ordinary text.
pub const CARD_READ_RATIO: f64 = 4.5;

/// A palette per card, and they are meant to clash (CARD_PALETTES): a recap read one card at a
/// time has nothing but colour to tell the reader they have moved on.
pub fn card_palette(kind: &str) -> Stops {
    let stops: [&str; 3] = match kind {
        "opening" => ["#1B1040", "#4C1D95", "#8E36D9"],
        "tracks" => ["#052E2B", "#07736B", "#007568"],
        "artists" => ["#3B0A2A", "#9D174D", "#B2357C"],
        "genres" => ["#2A1403", "#A94B00", "#866300"],
        "clock" => ["#07182E", "#1D4ED8", "#2268B8"],
        "numbers" => ["#170B2E", "#5B21B6", "#7946DF"],
        "closing" => ["#2B0A3D", "#7209B7", "#C30064"],
        "tapes" => ["#052A33", "#0E5E6E", "#15625A"],
        "tape" => ["#2A1A0B", "#6B4A28", "#7A5226"],
        "first" => ["#2A0F14", "#7A1F33", "#A8324F"],
        "obsession" => ["#2E0606", "#8F1414", "#B3261E"],
        "newFaces" => ["#0B2216", "#166534", "#16703F"],
        "album" => ["#1C1530", "#3F3478", "#5B4BB0"],
        "months" => ["#0A1E2E", "#155E75", "#0C6A84"],
        _ => ["#2B1203", "#9A3412", "#A63F0D"],
    };
    stops.map(str::to_string)
}

/// The quieter writing as it comes out over [stop]: the white let through, the stop under it.
pub fn soft_over(stop: &str) -> String {
    mix(stop, "#ffffff", CARD_SOFT_ALPHA)
}

/// Whether both kinds of writing on a card can be read on [stop] (readableUnder).
pub fn readable_under(stop: &str) -> bool {
    contrast("#ffffff", stop) >= CARD_READ_RATIO && contrast(&soft_over(stop), stop) >= CARD_READ_RATIO
}

/// Stops a card can be written on, from any stops at all (legibleStops): for the colours read
/// out of a cover, which can be as light as the cover is.
pub fn legible_stops(stops: &Stops) -> Stops {
    [legible_stop(&stops[0]), legible_stop(&stops[1]), legible_stop(&stops[2])]
}

/// One colour a card can be written on (legibleStop): [stop] taken down in lightness, its hue
/// kept, by the least that lets the writing clear the line.
pub fn legible_stop(stop: &str) -> String {
    if readable_under(stop) {
        return stop.to_string();
    }
    let lch = to_lch(stop);
    let mut l = lch.l;
    while l >= 0.0 {
        let candidate = from_lch(super::colour::Lch { l, ..lch });
        if readable_under(&candidate) {
            return candidate;
        }
        l -= 0.005;
    }
    "#000000".into()
}

/// Each kind of listener's own colours (LISTENER_PALETTES), as its picture was drawn on: the
/// night sky, a sunrise, a heart, a green that goes round, a compass's blue, a hurried amber, a
/// record's gold, and every colour at once in violet.
pub fn listener_palette(kind: &str) -> Option<Stops> {
    let stops: [&str; 3] = match kind {
        "night" => ["#070b22", "#141a3a", "#1e2550"],
        "early" => ["#2e1f52", "#7a3a62", "#a04a6a"],
        "devoted" => ["#2a0614", "#6a1430", "#8a1d40"],
        "repeat" => ["#0b241f", "#164036", "#1e5246"],
        "explorer" => ["#08182c", "#0f2440", "#1d4a6e"],
        "restless" => ["#1e1206", "#3a2410", "#5a3410"],
        "whole" => ["#120e06", "#2a2010", "#3a2a10"],
        "allRounder" => ["#1e1430", "#2a1a3a", "#4a2a5e"],
        _ => return None,
    };
    Some(stops.map(str::to_string))
}

/// Each kind of listener's accent (LISTENER_ACCENTS).
pub fn listener_accent(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "night" => "#fff2b0",
        "early" => "#ffe08a",
        "devoted" => "#ff8fa8",
        "repeat" => "#b8f5a0",
        "explorer" => "#9ad0ff",
        "restless" | "whole" => "#ffcf4a",
        "allRounder" => "#e5b8ff",
        _ => return None,
    })
}

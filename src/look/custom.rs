//! The Custom theme: the one somebody makes from two colours, or three (the phone's
//! src/lib/theme/custom.ts, with repair.ts, ported whole). The page and the accent are chosen,
//! and the card if the one the page would be given is not wanted; everything else, the bar, the
//! chip, the lines, the five levels of writing and the washes, is worked out so that it can be
//! read, a colour chosen giving way where it would not be. Held to the phone's own palettes for
//! the same colours (data/look.json).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::colour::{contrast, from_lch, ink_on, luminance, mix, parse, readable_on, to_hex, to_lch, Lch};

/// A palette as the phone writes one: each token's name and its `#rrggbb`.
pub type Palette = BTreeMap<String, String>;

/// The colours the theme is made from (CustomSeeds), each `#rrggbb`; no card for the one the
/// page would be given.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Seeds {
    pub background: String,
    pub accent: String,
    pub surface: Option<String>,
}

/// What it is before anybody has touched it (DEFAULT_SEEDS): a deep green-blue, an amber accent.
pub fn default_seeds() -> Seeds {
    Seeds { background: "#0f1f20".into(), accent: "#f2b05e".into(), surface: None }
}

/// Which of the three a control is for (SeedRole), in the order they are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Background,
    Accent,
    Surface,
}

pub const ROLES: [Role; 3] = [Role::Background, Role::Accent, Role::Surface];

impl Role {
    /// The token each one ends up as in the palette.
    pub fn token(self) -> &'static str {
        match self {
            Role::Background => "bg",
            Role::Accent => "accent",
            Role::Surface => "surface",
        }
    }

    /// A few colours to start from (SEED_PRESETS).
    pub fn presets(self) -> &'static [&'static str; 12] {
        match self {
            Role::Background => &[
                "#000000", "#121212", "#0f1f20", "#101a2e", "#1d1430", "#2a1418", "#14241a", "#2b2118", "#f4f4f6", "#fbf3f6",
                "#f3ecdf", "#eaf3f8",
            ],
            Role::Accent => &[
                "#ff8a8a", "#ff9f5a", "#f2b05e", "#e8d06a", "#8fd67a", "#5fd0b0", "#62c8e8", "#7ab8ff", "#9d9bff", "#c79bff",
                "#f08fd0", "#b0b0b0",
            ],
            Role::Surface => &[
                "#0e0e0e", "#1c1c1c", "#17292a", "#18243c", "#281d3e", "#361c21", "#1c3024", "#372b20", "#ffffff", "#fff9fb",
                "#fbf6ec", "#f6fbfe",
            ],
        }
    }

    /// What is picked for this one: none for the card worked out from the page.
    pub fn of(self, seeds: &Seeds) -> Option<String> {
        match self {
            Role::Background => Some(seeds.background.clone()),
            Role::Accent => Some(seeds.accent.clone()),
            Role::Surface => seeds.surface.clone(),
        }
    }

    /// [seeds] with this one set to [colour].
    pub fn with(self, seeds: &Seeds, colour: Option<String>) -> Seeds {
        let mut made = seeds.clone();
        match self {
            Role::Background => made.background = colour.unwrap_or(made.background),
            Role::Accent => made.accent = colour.unwrap_or(made.accent),
            Role::Surface => made.surface = colour,
        }
        made
    }
}

/// A colour somebody typed, as `#rrggbb` (seedColour): with the `#` or without, three digits or
/// six, either case; none for anything else, eight digits included (a page seen through is no page).
pub fn seed_colour(typed: &str) -> Option<String> {
    let trimmed = typed.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if digits.len() != 3 && digits.len() != 6 {
        return None;
    }
    parse(digits).map(|(rgb, _)| to_hex(rgb))
}

/// The seeds a stored setting means (seedsFrom): anything that is not three colours, the card
/// allowed to be missing, is the default whole, never half of it.
pub fn seeds_from(stored: Option<&str>) -> Seeds {
    let Some(stored) = stored.filter(|s| !s.is_empty()) else { return default_seeds() };
    let Ok(Value::Object(read)) = serde_json::from_str::<Value>(stored) else { return default_seeds() };
    let (Some(Value::String(background)), Some(Value::String(accent))) = (read.get("background"), read.get("accent")) else {
        return default_seeds();
    };
    let (Some(page), Some(one)) = (seed_colour(background), seed_colour(accent)) else { return default_seeds() };
    match read.get("surface") {
        None | Some(Value::Null) => Seeds { background: page, accent: one, surface: None },
        Some(Value::String(surface)) => match seed_colour(surface) {
            Some(card) => Seeds { background: page, accent: one, surface: Some(card) },
            None => default_seeds(),
        },
        Some(_) => default_seeds(),
    }
}

/// The seeds as they are kept (seedsToSetting): JSON, as the phone's JSON.stringify writes it.
pub fn seeds_to_setting(seeds: &Seeds) -> String {
    serde_json::to_string(seeds).expect("three colours write")
}

/// How far every ground is held from the far end of the scale (ROOM).
const ROOM: f64 = 4.5 * 1.5;

/// The luminance black and white are equally far from (MIDDLE).
const MIDDLE: f64 = 0.179;

/// A colour at another lightness, its hue and strength kept (tone).
fn tone(colour: &str, l: f64) -> String {
    from_lch(Lch { l: l.clamp(0.0, 1.0), ..to_lch(colour) })
}

/// A colour a step lighter, or darker with a negative step, the size a little white or black
/// paint would make, its own hue and strength kept (stepped).
fn stepped(colour: &str, amount: f64) -> String {
    let painted = mix(colour, if amount >= 0.0 { "#ffffff" } else { "#000000" }, amount.abs());
    tone(colour, to_lch(&painted).l)
}

fn min_contrast(colour: &str, grounds: &[String]) -> f64 {
    grounds.iter().map(|ground| contrast(colour, ground)).fold(f64::INFINITY, f64::min)
}

/// Ink of one hue at the lightness that stands just [ratio] from every ground, found by
/// halving (inkAt); white or black where even the far end is not far enough.
fn ink_at(c: f64, h: f64, grounds: &[String], ratio: f64, dark: bool) -> String {
    let far = if dark { 1.0 } else { 0.0 };
    let loud = |l: f64| min_contrast(&from_lch(Lch { l, c, h }), grounds) >= ratio;
    if !loud(far) {
        return if dark { "#ffffff".into() } else { "#000000".into() };
    }
    let (mut quiet, mut enough) = (1.0 - far, far);
    for _ in 0..12 {
        let middle = (quiet + enough) / 2.0;
        if loud(middle) {
            enough = middle;
        } else {
            quiet = middle;
        }
    }
    from_lch(Lch { l: enough, c, h })
}

struct Grounds {
    page: String,
    bar: String,
    card: String,
    chip: String,
}

/// The page, a card and a chip, from what was chosen (grounds): moved together a hundredth at a
/// time until the one nearest the middle leaves the room writing needs.
fn grounds(seeds: &Seeds, dark: bool) -> Grounds {
    let far_end = vec![if dark { "#ffffff" } else { "#000000" }.to_string()];
    let away = if dark { -0.01 } else { 0.01 };
    let roomy = |colour: &str| contrast(colour, &far_end[0]) >= ROOM;
    let mut page = readable_on(&seeds.background, &far_end, ROOM);
    let mut chosen = seeds.surface.as_deref().map(|surface| readable_on(surface, &far_end, ROOM));

    let laid = |page: &str, chosen: &Option<String>| -> (String, String, String) {
        if dark {
            let card = chosen.clone().unwrap_or_else(|| stepped(page, 0.045));
            let front = if luminance(&card) >= luminance(page) { card.clone() } else { page.to_string() };
            // A page that is black is black to its edges: the bar of an OLED is off as well.
            let bar = if luminance(page) < 0.002 { page.to_string() } else { stepped(page, 0.02) };
            return (bar, card, stepped(&front, 0.04));
        }
        let above = to_lch(page).l <= 0.975;
        let card = chosen.clone().unwrap_or_else(|| {
            if above { tone(page, to_lch(page).l + 0.035) } else { stepped(page, -0.035) }
        });
        let back = if luminance(&card) <= luminance(page) { card.clone() } else { page.to_string() };
        let bar = if above { tone(page, to_lch(page).l + 0.02) } else { page.to_string() };
        (bar, card, stepped(&back, -0.04))
    };

    let mut made = laid(&page, &chosen);
    let mut step = 0;
    while step < 100 && !(roomy(&page) && roomy(&made.1) && roomy(&made.2)) {
        let card_in_the_way = chosen.as_deref().is_some_and(|card| {
            if dark { luminance(card) > luminance(&page) } else { luminance(card) < luminance(&page) }
        });
        match chosen.as_deref() {
            Some(card) if card_in_the_way => chosen = Some(tone(card, to_lch(card).l + away)),
            _ => page = tone(&page, to_lch(&page).l + away),
        }
        made = laid(&page, &chosen);
        step += 1;
    }
    Grounds { page, bar: made.0, card: made.1, chip: made.2 }
}

/// The plain theme on the same side (the phone's `light`/`dark`), for the signals it keeps.
static PLAIN: LazyLock<(Palette, Palette)> = LazyLock::new(|| {
    let themes: Value = serde_json::from_str(include_str!("../../theme/themes.json")).expect("theme/themes.json reads");
    let of = |id: &str| -> Palette {
        let theme = themes["themes"].as_array().and_then(|all| all.iter().find(|t| t["id"] == id)).expect("the plain themes are there");
        serde_json::from_value(theme["colours"].clone()).expect("a palette reads")
    };
    (of("light"), of("dark"))
});

fn at(palette: &Palette, token: &str) -> String {
    palette.get(token).cloned().unwrap_or_default()
}

/// The whole palette for [seeds], and whether it came out dark (customColours).
pub fn custom_colours(seeds: &Seeds) -> (bool, Palette) {
    let defaults = default_seeds();
    let given = Seeds {
        background: seed_colour(&seeds.background).unwrap_or(defaults.background),
        accent: seed_colour(&seeds.accent).unwrap_or(defaults.accent),
        surface: seeds.surface.as_deref().and_then(seed_colour),
    };
    let dark = luminance(&given.background) <= MIDDLE;
    let plain = if dark { &PLAIN.1 } else { &PLAIN.0 };
    let Grounds { page, bar, card, chip } = grounds(&given, dark);
    let written = vec![page.clone(), bar.clone(), card.clone(), chip.clone()];

    let mut c = Palette::new();
    let mut put = |token: &str, colour: String| {
        c.insert(token.to_string(), colour);
    };
    put("bg", page.clone());
    put("bar", bar);
    put("surface", card);
    put("surfaceRaised", chip.clone());
    if dark {
        put("border", stepped(&chip, 0.03));
        put("borderStrong", stepped(&chip, 0.12));
        put("switchTrack", stepped(&chip, 0.03));
        put("switchThumb", stepped(&chip, 0.33));
    } else {
        put("border", stepped(&chip, -0.045));
        put("borderStrong", stepped(&chip, -0.17));
        put("switchTrack", stepped(&chip, -0.11));
        put("switchThumb", "#ffffff".into());
    }

    let from = to_lch(&page);
    let (tint_c, tint_h) = ((from.c * 0.5).min(0.02), from.h);
    let far_ink = if dark { "#ffffff" } else { "#000000" };
    let most = written.iter().map(|ground| contrast(far_ink, ground)).fold(f64::INFINITY, f64::min);
    let share = (most / 4.8).cbrt().max(1.0);
    let text = ink_at(tint_c, tint_h, &written, most.min(13.0), dark);
    put("text", text.clone());
    put("textSecondary", ink_at(tint_c, tint_h, &written, (4.8 * share * share).min(7.6), dark));
    put("textMuted", ink_at(tint_c, tint_h, &written, (4.8 * share).min(5.8), dark));
    put("textFaint", ink_at(tint_c, tint_h, &written, 4.8, dark));
    put("textDisabled", ink_at(tint_c, tint_h, &written, 2.6, dark));
    put("primary", text.clone());
    put("onPrimary", page.clone());

    let accent = readable_on(&given.accent, &written, 4.5);
    let danger0 = readable_on(&at(plain, "danger"), &written, 4.5);
    let success0 = readable_on(&at(plain, "success"), &written, 4.5);
    let far = vec![far_ink.to_string()];
    let wash = |colour: &str| readable_on(&mix(&page, colour, 0.12), &far, ROOM);
    let danger_soft = wash(&danger0);
    let success_soft = wash(&success0);
    put("onAccent", ink_on(&accent, &page, &text));
    put("accentMuted", mix(&page, &accent, if dark { 0.32 } else { 0.36 }));
    put("accentSoft", wash(&accent));
    put("accent", accent);
    let with = |soft: &str| written.iter().cloned().chain([soft.to_string()]).collect::<Vec<_>>();
    put("danger", readable_on(&danger0, &with(&danger_soft), 4.5));
    put("dangerSoft", danger_soft);
    put("success", readable_on(&success0, &with(&success_soft), 4.5));
    put("successSoft", success_soft);
    put("warning", readable_on(&at(plain, "warning"), &written, 4.5));
    put("scrim", at(plain, "scrim"));
    // A faint wash over black is fainter than the same wash over grey (themes/black.ts).
    put("pressed", if dark && luminance(&page) < 0.01 { "#ffffff1f".into() } else { at(plain, "pressed") });
    put("selected", chip);
    put("onSelected", text);
    put("outline", "#00000000".into());

    let mut repaired = repaired(c, dark, 4.5);
    // What is chosen is a chip with the words' colour on it, of the palette as it ended up.
    let (chip, text) = (at(&repaired, "surfaceRaised"), at(&repaired, "text"));
    repaired.insert("selected".into(), chip);
    repaired.insert("onSelected".into(), text);
    (dark, repaired)
}

/// A palette made to keep the promises screens rely on (repair.ts `repaired`): grounds that can
/// be written on, every level of writing read on them and quieter down the list, fills written
/// on, only lightness moved and only as far as it must be.
pub fn repaired(palette: Palette, dark: bool, ratio: f64) -> Palette {
    let mut c = palette;
    let far_end = vec![if dark { "#ffffff" } else { "#000000" }.to_string()];
    for ground in ["bg", "bar", "surface", "surfaceRaised", "accentSoft", "dangerSoft", "successSoft"] {
        let mended = readable_on(&at(&c, ground), &far_end, ratio * 1.5);
        c.insert(ground.into(), mended);
    }
    let grounds = vec![at(&c, "bg"), at(&c, "bar"), at(&c, "surface")];
    let with_chip: Vec<String> = grounds.iter().cloned().chain([at(&c, "surfaceRaised")]).collect();
    let mend = |c: &mut Palette, token: &str, on: &[String]| {
        let mended = readable_on(&at(c, token), on, ratio);
        c.insert(token.into(), mended);
    };
    mend(&mut c, "text", &with_chip);
    mend(&mut c, "textSecondary", &with_chip);
    mend(&mut c, "textMuted", &grounds);
    mend(&mut c, "textFaint", &grounds);

    let bg = at(&c, "bg");
    let loudness = |c: &Palette, token: &str| contrast(&at(c, token), &bg);
    for (quieter, louder) in [("textSecondary", "text"), ("textMuted", "textSecondary"), ("textFaint", "textMuted"), ("textDisabled", "textFaint")] {
        if loudness(&c, quieter) > loudness(&c, louder) {
            let same = at(&c, louder);
            c.insert(quieter.into(), same);
        }
    }

    mend(&mut c, "accent", &with_chip);
    mend(&mut c, "warning", &grounds);
    let danger_on: Vec<String> = grounds.iter().cloned().chain([at(&c, "dangerSoft")]).collect();
    mend(&mut c, "danger", &danger_on);
    let success_on: Vec<String> = grounds.iter().cloned().chain([at(&c, "successSoft")]).collect();
    mend(&mut c, "success", &success_on);
    mend(&mut c, "primary", &with_chip);

    if contrast(&at(&c, "onPrimary"), &at(&c, "primary")) < ratio {
        let ink = ink_on(&at(&c, "primary"), &bg, &at(&c, "text"));
        c.insert("onPrimary".into(), ink);
    }
    if contrast(&at(&c, "onAccent"), &at(&c, "accent")) < ratio {
        let ink = ink_on(&at(&c, "accent"), &bg, &at(&c, "text"));
        c.insert("onAccent".into(), ink);
    }
    let mut step = 0;
    while step < 10 && contrast(&at(&c, "text"), &at(&c, "accentSoft")) < ratio {
        let thinned = mix(&at(&c, "accentSoft"), &bg, 0.3);
        c.insert("accentSoft".into(), thinned);
        step += 1;
    }
    c
}

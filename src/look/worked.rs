//! The themes worked out from what is around them, as the phone works them out: Cover flat, dark
//! and light (themes/cover.ts, themes/coverLight.ts on coverAccent.ts: the default palette
//! turned toward the colour of the record playing), and System colours (themes/material.ts on
//! material.ts: a palette from the system's ramps of colour). Ported whole, with the washes of a
//! bar (effects.ts `barWashOf`, `frostedWashOf`) and the depth a cover lends a flat theme
//! (flatDepth.ts `withDepth`), and held to the phone's own answers (data/worked-themes.json).
//!
//! Android makes its ramps from the wallpaper; the desktop has no wallpaper colours to ask for,
//! but every system it runs on has an accent colour of its own, and Android's ramps are made from
//! one seed colour (Monet's tonal spot), so they are made here the same way from that (`ramps_of`).

use std::collections::BTreeMap;

use material_colors::color::Rgb;
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;

use super::custom::{repaired, Palette};
use crate::colour::{contrast, from_lch, ink_on, luminance, mix, parse, readable_on, to_hex, to_lch, with_alpha, Lch};

/// Below this much chroma a colour is a grey with an opinion: no accent is made of it (GREY).
const GREY: f64 = 0.035;
/// Where an accent has to sit to be one (LIGHTEST, DARKEST, WEAKEST, STRONGEST).
const LIGHTEST: f64 = 0.84;
const DARKEST: f64 = 0.72;
const WEAKEST: f64 = 0.09;
const STRONGEST: f64 = 0.15;

/// A finish (a pane's light, the chosen one's mark) as CSS: its layers, the first on top, and
/// its inset shadows; as themes.json writes one.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Deserialize)]
pub struct FinishCss {
    pub layers: Vec<String>,
    pub insets: Vec<String>,
}

/// A theme as it is worked out: its base and palette, the washes of its bars, its page as CSS
/// layers (the first on top), the chosen one's mark, and whether a pane and a card keep the light
/// of the theme it is made from (Cover flat) or have none (System colours).
#[derive(Debug, Clone, PartialEq)]
pub struct Worked {
    pub dark: bool,
    pub colours: Palette,
    pub bar_wash: String,
    pub frosted_wash: String,
    pub page: Vec<String>,
    pub mark: Option<FinishCss>,
    pub own_finish: bool,
}

/// The one colour of a cover to make an accent of: the middle of its three stops (coverColour).
pub fn cover_colour(stops: &[String]) -> Option<&str> {
    stops.get(1.min(stops.len().saturating_sub(1))).map(String::as_str)
}

/// The stops of a cover that has a colour, none for a grey one (colouredStops): [main] is the
/// colour the stops were made from, which says whether there was one.
pub fn coloured_stops(stops: [String; 3], main: &str) -> Option<Vec<String>> {
    (to_lch(main).c >= GREY).then(|| stops.to_vec())
}

fn at(palette: &Palette, token: &str) -> String {
    palette.get(token).cloned().unwrap_or_default()
}

/// An accent from a cover's colour on the neutrals it is used with (accentFrom): its hue kept,
/// its lightness and strength brought inside what reads as an accent, then lifted until it
/// clears 4.5:1 on every ground it is written on. The accent, what is written on it, and its two
/// quieter fills; none for a grey.
pub fn accent_from(cover: &str, neutrals: &Palette) -> Option<[(&'static str, String); 4]> {
    let from = to_lch(cover);
    if from.c < GREY {
        return None;
    }
    let placed = from_lch(Lch { l: from.l.clamp(DARKEST, LIGHTEST), c: from.c.clamp(WEAKEST, STRONGEST), h: from.h });
    let grounds = ["bg", "bar", "surface", "surfaceRaised"].map(|token| at(neutrals, token));
    let accent = readable_on(&placed, &grounds, 4.5);
    let bg = at(neutrals, "bg");
    Some([
        ("onAccent", ink_on(&accent, &bg, "#ffffff")),
        ("accentMuted", mix(&bg, &accent, 0.32)),
        ("accentSoft", mix(&bg, &accent, 0.12)),
        ("accent", accent),
    ])
}

/// How much of the cover's colour each neutral takes, by night and by day, as OKLCH chroma (TINTS).
fn tints(dark: bool) -> &'static [(&'static str, f64)] {
    if dark {
        &[("bg", 0.022), ("bar", 0.026), ("surface", 0.03), ("surfaceRaised", 0.034), ("border", 0.04), ("borderStrong", 0.045), ("selected", 0.05), ("switchTrack", 0.04)]
    } else {
        &[("bg", 0.018), ("bar", 0.016), ("surface", 0.01), ("surfaceRaised", 0.02), ("border", 0.03), ("borderStrong", 0.035), ("selected", 0.04), ("switchTrack", 0.03)]
    }
}

/// [neutrals] turned toward the hue of [cover] (neutralsFrom): none for a grey.
pub fn neutrals_from(cover: &str, neutrals: &Palette, dark: bool) -> Option<Palette> {
    let from = to_lch(cover);
    if from.c < GREY {
        return None;
    }
    let mut turned = neutrals.clone();
    for &(token, chroma) in tints(dark) {
        let Some(was) = neutrals.get(token) else { continue };
        let lower = |s: &str| s.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
        let hex = was.strip_prefix('#').filter(|hex| (hex.len() == 6 || hex.len() == 8) && lower(hex));
        if hex.is_none() {
            continue;
        }
        let rgb = &was[..7];
        let made = turned_to(rgb, to_lch(rgb).c.max(chroma), from.h);
        turned.insert(token.into(), format!("{made}{}", &was[7..]));
    }
    Some(turned)
}

/// [colour] at [chroma] of hue [hue], as light as it was by luminance (turnedTo).
fn turned_to(colour: &str, chroma: f64, hue: f64) -> String {
    let want = luminance(colour);
    let (mut low, mut high) = (0.0, 1.0);
    let mut made = colour.to_string();
    for _ in 0..24 {
        let l = (low + high) / 2.0;
        made = from_lch(Lch { l, c: chroma, h: hue });
        if luminance(&made) < want {
            low = l;
        } else {
            high = l;
        }
    }
    made
}

/// The least of the page's colour a bar's wash is (BAR_WASH_LEAST), the ink it is held to 4.5:1
/// under (BAR_INK), and how much thinner the wash is over a blur (FROSTED_WASH).
const BAR_WASH_LEAST: f64 = 0.6;
const BAR_INK: [&str; 3] = ["text", "textMuted", "textFaint"];
const FROSTED_WASH: f64 = 0.8;

/// One colour laid over another at the strength its alpha says, as one flat colour (laid).
fn laid(wash: &str, ground: &str) -> String {
    let (Some((top, alpha)), Some((under, _))) = (parse(wash), parse(ground)) else { return ground.to_string() };
    to_hex([0, 1, 2].map(|i| top[i] * alpha + under[i] * (1.0 - alpha)))
}

/// How much of the page's colour a bar's wash is (barWashAlpha): the least that keeps the bar's
/// writing readable over black and over white.
fn bar_wash_alpha(c: &Palette) -> f64 {
    let bg = at(c, "bg");
    let reads = |wash: &str| ["#000000", "#ffffff"].iter().all(|under| BAR_INK.iter().all(|ink| contrast(&at(c, ink), &laid(wash, under)) >= 4.5));
    let mut alpha = BAR_WASH_LEAST;
    while alpha < 1.0 && !reads(&with_alpha(&bg, alpha)) {
        alpha = (alpha + 0.01).min(1.0);
    }
    alpha
}

/// The washes of a bar over the page and over a blur (barWashOf, frostedWashOf), for a theme
/// with no tint of its own.
pub fn washes(c: &Palette) -> (String, String) {
    let alpha = bar_wash_alpha(c);
    let bg = at(c, "bg");
    (with_alpha(&bg, alpha), with_alpha(&bg, alpha * FROSTED_WASH))
}

/// The chosen one's fill and ring from its two shades (flatDepth.ts `chosen`).
fn chosen(from: &str, to: &str) -> FinishCss {
    let alpha_of = |colour: &str| if colour.len() == 9 { f64::from(u8::from_str_radix(&colour[7..], 16).unwrap_or(0)) / 255.0 } else { 1.0 };
    let with = |colour: &str, alpha: f64| format!("{}{:02x}", &colour[..7], crate::stats::clock::js_round(alpha.min(1.0) * 255.0) as u8);
    let end = with(to, alpha_of(to).max(alpha_of(from) / 2.0));
    FinishCss {
        layers: vec![format!("linear-gradient(90deg, {from} 0%, {end} 100%)")],
        insets: vec![format!("inset 0 0 0 1px {}", with(from, alpha_of(from) * 2.4))],
    }
}

/// Cover flat (cover.ts, coverLight.ts): [base], the default palette by night or by day, turned
/// toward the colour of the cover read as [stops], with a glow of it in the page's corner and the
/// chosen one two shades of it. None where there is no colour to turn it to: the theme is then
/// the default exactly, as it is written.
pub fn cover_theme(base: &Palette, dark: bool, stops: Option<&[String]>) -> Option<Worked> {
    let cover = cover_colour(stops?)?;
    let neutrals = neutrals_from(cover, base, dark)?;
    let accent = accent_from(cover, &neutrals)?;
    let mut colours = neutrals;
    colours.extend(accent.into_iter().map(|(token, colour)| (token.to_string(), colour)));
    let glow = at(&colours, "accent")[..7].to_string();
    // The glow and the edge a little stronger by night (24) than by day (1f).
    let strength = if dark { "24" } else { "1f" };
    colours.insert("outline".into(), format!("{glow}{strength}"));
    let bg = at(&colours, "bg");
    let page = vec![
        format!("radial-gradient(circle at 85% 0%, {glow}{strength} 0%, {glow}00 55%)"),
        // One colour down the page: no foot of the plain theme's grey under a tinted page.
        format!("linear-gradient(180deg, {bg} 0%, {bg} 100%)"),
    ];
    let (bar_wash, frosted_wash) = washes(&colours);
    Some(Worked { dark, colours, bar_wash, frosted_wash, page, mark: Some(chosen(&format!("{glow}38"), &format!("{glow}14"))), own_finish: true })
}

/// The tones a system gives each ramp, in the order they arrive (TONES), and the lightness each
/// is made at (L* in HCT: tone 0 white, 1000 black, as Android's ColorScheme makes them).
pub const TONES: [u32; 13] = [0, 10, 50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000];
const LIGHTNESS: [i32; 13] = [100, 99, 95, 90, 80, 70, 60, 50, 40, 30, 20, 10, 0];

/// A system's four ramps of thirteen tones (SystemPalette).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ramps {
    pub accent1: Vec<String>,
    pub accent2: Vec<String>,
    pub neutral1: Vec<String>,
    pub neutral2: Vec<String>,
}

/// The ramps Android makes from one seed colour (Monet's tonal spot, Android 13 and later: the
/// accent at chroma 36, the second accent 16, the neutrals 6 and 8, all at the seed's hue).
pub fn ramps_of(seed: &str) -> Option<Ramps> {
    let (rgb, _) = parse(seed)?;
    let hue = Hct::new(Rgb::new(rgb[0] as u8, rgb[1] as u8, rgb[2] as u8)).get_hue();
    let ramp = |chroma: f64| {
        let palette = TonalPalette::of(hue, chroma);
        LIGHTNESS
            .iter()
            .map(|&tone| {
                let made = palette.tone(tone);
                to_hex([made.red, made.green, made.blue].map(f64::from))
            })
            .collect()
    };
    Some(Ramps { accent1: ramp(36.0), accent2: ramp(16.0), neutral1: ramp(6.0), neutral2: ramp(8.0) })
}

/// The palette of one base from a system's ramps (materialColours): the first neutral ramp for
/// the page, the surfaces and the writing, the second for the quieter writing and the lines, the
/// first accent ramp for the accent; the signals, the scrim and the press [plain]'s. Mended to
/// be read (repaired), and the chosen one a chip of the words' colour.
pub fn material_colours(system: &Ramps, dark: bool, plain: &Palette) -> Palette {
    let tone = |ramp: &[String], tone: u32| ramp[TONES.iter().position(|&t| t == tone).unwrap_or(0)].clone();
    let n1 = |t| tone(&system.neutral1, t);
    let n2 = |t| tone(&system.neutral2, t);
    let a1 = |t| tone(&system.accent1, t);
    let a2 = |t| tone(&system.accent2, t);
    let mut c: Palette = BTreeMap::new();
    let mut put = |token: &str, colour: String| {
        c.insert(token.to_string(), colour);
    };
    for token in ["danger", "dangerSoft", "success", "successSoft", "warning", "scrim", "pressed", "selected", "onSelected"] {
        put(token, at(plain, token));
    }
    // No edge round a card: the plain theme's is drawn with its depth, which this is without.
    put("outline", "#00000000".into());
    if dark {
        put("bg", n1(900));
        put("bar", mix(&n1(900), &n1(800), 0.2));
        put("surface", mix(&n1(900), &n1(800), 0.45));
        put("surfaceRaised", mix(&n1(800), &n1(700), 0.15));
        put("border", mix(&n2(800), &n2(700), 0.35));
        put("borderStrong", n2(600));
        put("text", n1(100));
        put("textSecondary", n2(200));
        put("textMuted", mix(&n2(200), &n2(300), 0.6));
        put("textFaint", n2(300));
        put("textDisabled", n2(500));
        put("primary", n1(100));
        put("onPrimary", n1(900));
        put("accent", a1(200));
        put("onAccent", a1(800));
        put("accentMuted", a1(700));
        put("accentSoft", mix(&n1(900), &a2(700), 0.5));
        put("switchTrack", n2(700));
        put("switchThumb", n2(400));
    } else {
        put("bg", n1(50));
        put("bar", mix(&n1(10), &n1(50), 0.4));
        put("surface", n1(10));
        put("surfaceRaised", mix(&n1(50), &n1(100), 0.6));
        put("border", n2(100));
        put("borderStrong", n2(300));
        put("text", n1(900));
        put("textSecondary", n2(700));
        put("textMuted", mix(&n2(700), &n2(600), 0.6));
        put("textFaint", n2(600));
        put("textDisabled", n2(400));
        put("primary", n1(900));
        put("onPrimary", n1(10));
        put("accent", a1(600));
        put("onAccent", a1(0));
        put("accentMuted", a1(200));
        put("accentSoft", mix(&a2(50), &a2(100), 0.5));
        put("switchTrack", n2(200));
        put("switchThumb", n1(0));
    }
    let mut made = repaired(c, dark, 4.5);
    let (chip, text) = (at(&made, "surfaceRaised"), at(&made, "text"));
    made.insert("selected".into(), chip);
    made.insert("onSelected".into(), text);
    made
}

/// System colours (material.ts) on the system's side [dark] from its [ramps]: none where there
/// are none, the theme being then the default of that side.
pub fn system_theme(ramps: Option<&Ramps>, dark: bool, plain: &Palette) -> Option<Worked> {
    let colours = material_colours(ramps?, dark, plain);
    let (bar_wash, frosted_wash) = washes(&colours);
    Some(Worked { dark, colours, bar_wash, frosted_wash, page: Vec::new(), mark: None, own_finish: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        base: String,
        colours: Palette,
        bar_wash: String,
        frosted_wash: String,
        page: Vec<String>,
        finish: Option<FinishCss>,
        mark: Option<FinishCss>,
        card: Option<FinishCss>,
    }

    #[derive(Deserialize)]
    struct Cover {
        id: String,
        stops: Option<Vec<String>>,
        theme: Entry,
    }

    #[derive(Deserialize)]
    struct System {
        system: Option<Ramps>,
        scheme: String,
        theme: Entry,
    }

    #[derive(Deserialize)]
    struct File {
        covers: Vec<Cover>,
        systems: Vec<System>,
    }

    #[derive(Deserialize)]
    struct ThemeFile {
        themes: Vec<WrittenTheme>,
    }

    #[derive(Deserialize)]
    struct WrittenTheme {
        id: String,
        colours: Palette,
        glass: WrittenGlass,
        page: Vec<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WrittenGlass {
        bar_wash: String,
        frosted_wash: String,
        finish: Option<FinishCss>,
        mark: Option<FinishCss>,
        card: Option<FinishCss>,
    }

    fn phone() -> File {
        serde_json::from_str(include_str!("../../data/worked-themes.json")).expect("data/worked-themes.json reads")
    }

    fn written(id: &str) -> WrittenTheme {
        let file: ThemeFile = serde_json::from_str(include_str!("../../theme/themes.json")).expect("theme/themes.json reads");
        file.themes.into_iter().find(|theme| theme.id == id).expect("the theme is written")
    }

    #[test]
    fn a_cover_turns_the_default_palette_as_the_phone_does() {
        for case in phone().covers {
            let dark = case.id == "cover";
            let plain = written(if dark { "dark" } else { "light" });
            let worked = cover_theme(&plain.colours, dark, case.stops.as_deref());
            let said = format!("{} under {:?}", case.id, case.stops);
            let want = &case.theme;
            assert_eq!(want.base == "dark", dark, "{said}");
            match worked {
                Some(worked) => {
                    assert_eq!(worked.colours, want.colours, "{said}");
                    assert_eq!((&worked.bar_wash, &worked.frosted_wash), (&want.bar_wash, &want.frosted_wash), "{said}");
                    assert_eq!(worked.page, want.page, "{said}");
                    assert_eq!(worked.mark.as_ref(), want.mark.as_ref(), "{said}");
                    assert!(worked.own_finish, "{said}");
                    assert_eq!((&plain.glass.finish, &plain.glass.card), (&want.finish, &want.card), "{said}: the light of the plain theme");
                }
                // No colour: the default as it is written.
                None => {
                    assert_eq!(plain.colours, want.colours, "{said}");
                    assert_eq!((&plain.glass.bar_wash, &plain.glass.frosted_wash), (&want.bar_wash, &want.frosted_wash), "{said}");
                    assert_eq!((&plain.page, &plain.glass.mark), (&want.page, &want.mark), "{said}");
                }
            }
        }
    }

    #[test]
    fn a_plain_themes_washes_are_the_ones_the_phone_wrote() {
        for id in ["dark", "light"] {
            let theme = written(id);
            assert_eq!(washes(&theme.colours), (theme.glass.bar_wash, theme.glass.frosted_wash), "{id}");
        }
    }

    #[test]
    fn system_colours_are_made_from_the_ramps_as_the_phone_makes_them() {
        for case in phone().systems {
            let dark = case.scheme == "dark";
            let plain = written(if dark { "dark" } else { "light" });
            let said = format!("{} from {:?}", case.scheme, case.system.as_ref().map(|r| &r.accent1[7]));
            let want = &case.theme;
            assert_eq!(want.base == "dark", dark, "{said}");
            match system_theme(case.system.as_ref(), dark, &plain.colours) {
                Some(worked) => {
                    assert_eq!(worked.colours, want.colours, "{said}");
                    assert_eq!((&worked.bar_wash, &worked.frosted_wash), (&want.bar_wash, &want.frosted_wash), "{said}");
                    assert_eq!(worked.page, want.page, "{said}");
                    assert!(want.finish.is_none() && want.mark.is_none() && want.card.is_none(), "{said}: no depth");
                }
                None => assert_eq!(plain.colours, want.colours, "{said}"),
            }
        }
    }

    #[test]
    fn ramps_from_a_seed_run_from_white_to_black_at_the_seeds_hue() {
        let ramps = ramps_of("#3d7bd9").expect("a colour");
        for ramp in [&ramps.accent1, &ramps.accent2, &ramps.neutral1, &ramps.neutral2] {
            assert_eq!(ramp.len(), TONES.len());
            assert_eq!((ramp[0].as_str(), ramp[12].as_str()), ("#ffffff", "#000000"));
            let light: Vec<f64> = ramp.iter().map(|tone| to_lch(tone).l).collect();
            assert!(light.windows(2).all(|pair| pair[0] > pair[1]), "darker down the ramp: {ramp:?}");
        }
        // The accent a blue, its mid tone near the seed's hue; the neutrals near grey.
        let mid = to_lch(&ramps.accent1[7]);
        assert!(mid.c > 0.06 && (mid.h - to_lch("#3d7bd9").h).abs() < 12.0, "{mid:?}");
        assert!(to_lch(&ramps.neutral1[7]).c < 0.03);
        // And a palette made of them reads, as the phone's own would.
        let plain = written("dark").colours;
        let made = material_colours(&ramps, true, &plain);
        assert!(contrast(&made["text"], &made["bg"]) >= 4.5 && contrast(&made["accent"], &made["surface"]) >= 4.5);
        assert!(ramps_of("not a colour").is_none());
    }

    #[test]
    fn a_grey_cover_lends_no_colour() {
        let stops = ["#202020".to_string(), "#606060".into(), "#a0a0a0".into()];
        assert_eq!(coloured_stops(stops.clone(), "#5a5a5a"), None);
        assert_eq!(coloured_stops(stops.clone(), "#a3207f").as_deref(), Some(&stops[..]));
        assert_eq!(cover_colour(&stops), Some("#606060"));
        assert_eq!(cover_colour(&stops[..1]), Some("#202020"));
    }
}

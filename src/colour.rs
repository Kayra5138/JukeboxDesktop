//! The arithmetic of colours, the phone's src/lib/theme/colour.ts ported whole: the recap's
//! cards are worked out with it, and the Custom theme's palette (look::custom). Colours are the phone's
//! `#rrggbb` (and `#rrggbbaa`) strings, so that every step can be held to the phone's own answer;
//! the drawing reads them as paint at the end (`rgba`). Lightness and hue in OKLCH, as there.

/// Lightness from nought to one, chroma from nought to about a third, hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

/// The red, green and blue of `#rgb`, `#rrggbb` or `#rrggbbaa`, each out of 255, and the alpha
/// out of one (parseColour). None for anything else.
pub fn parse(colour: &str) -> Option<([f64; 3], f64)> {
    let hex = colour.trim().trim_start_matches('#');
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
    if full.len() != 6 && full.len() != 8 {
        return None;
    }
    let at = |from: usize| f64::from(u8::from_str_radix(&full[from..from + 2], 16).unwrap_or(0));
    Some(([at(0), at(2), at(4)], if full.len() == 8 { at(6) / 255.0 } else { 1.0 }))
}

/// A channel as two hex digits, rounded as JavaScript's Math.round rounds.
fn two(value: f64) -> String {
    format!("{:02x}", crate::stats::clock::js_round(value).clamp(0.0, 255.0) as u8)
}

/// `#rrggbb` (toHex).
pub fn to_hex([r, g, b]: [f64; 3]) -> String {
    format!("#{}{}{}", two(r), two(g), two(b))
}

/// A colour at part strength (withAlpha): one that already carries an alpha comes out carrying
/// the two multiplied; one that cannot be read comes back as it was.
pub fn with_alpha(colour: &str, alpha: f64) -> String {
    let Some((rgb, own)) = parse(colour) else { return colour.to_string() };
    let strength = alpha.clamp(0.0, 1.0) * own;
    format!("{}{}", to_hex(rgb), two(strength * 255.0))
}

fn linear(channel: f64) -> f64 {
    let value = channel / 255.0;
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn encoded(value: f64) -> f64 {
    let clipped = value.clamp(0.0, 1.0);
    255.0 * if clipped <= 0.0031308 { clipped * 12.92 } else { 1.055 * clipped.powf(1.0 / 2.4) - 0.055 }
}

/// How bright a colour is to the eye, as WCAG reckons it (luminance); an alpha is ignored.
pub fn luminance(colour: &str) -> f64 {
    let Some(([r, g, b], _)) = parse(colour) else { return 0.0 };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG's contrast between two colours (contrast): one for the same colour twice, twenty-one for
/// black on white.
pub fn contrast(a: &str, b: &str) -> f64 {
    let (one, other) = (luminance(a), luminance(b));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// The colour [amount] of the way from [from] to [to], channel by channel (mix).
pub fn mix(from: &str, to: &str, amount: f64) -> String {
    let (Some((a, _)), Some((b, _))) = (parse(from), parse(to)) else { return from.to_string() };
    to_hex([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * amount))
}

pub fn to_lch(colour: &str) -> Lch {
    let Some((rgb, _)) = parse(colour) else { return Lch { l: 0.0, c: 0.0, h: 0.0 } };
    let [r, g, b] = rgb.map(linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let lightness = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let bee = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    let hue = bee.atan2(a) * 180.0 / std::f64::consts::PI;
    Lch { l: lightness, c: a.hypot(bee), h: if hue < 0.0 { hue + 360.0 } else { hue } }
}

/// The linear red, green and blue of an OKLCH colour, which may fall outside the screen's.
fn unclipped(Lch { l, c, h }: Lch) -> [f64; 3] {
    let a = c * (h * std::f64::consts::PI / 180.0).cos();
    let b = c * (h * std::f64::consts::PI / 180.0).sin();
    let long = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let medium = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let short = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
        -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
        -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
    ]
}

/// An OKLCH colour as a `#rrggbb` a screen can show (fromLch): one asked for outside what there
/// is gives up chroma until it fits, keeping its hue.
pub fn from_lch(lch: Lch) -> String {
    let l = lch.l.clamp(0.0, 1.0);
    let fits = |rgb: [f64; 3]| rgb.iter().all(|&v| (-0.0005..=1.0005).contains(&v));
    let mut c = lch.c.max(0.0);
    let mut rgb = unclipped(Lch { l, c, h: lch.h });
    if !fits(rgb) {
        let (mut low, mut high) = (0.0, c);
        for _ in 0..18 {
            c = (low + high) / 2.0;
            if fits(unclipped(Lch { l, c, h: lch.h })) {
                low = c;
            } else {
                high = c;
            }
        }
        rgb = unclipped(Lch { l, c: low, h: lch.h });
    }
    to_hex(rgb.map(encoded))
}

/// Whichever of two inks is the easier to read on a fill (inkOn).
pub fn ink_on(fill: &str, one: &str, other: &str) -> String {
    if contrast(one, fill) >= contrast(other, fill) { one.to_string() } else { other.to_string() }
}

/// A colour made readable on everything it will be written on by moving its lightness alone
/// (readableOn): away from the grounds a hundredth at a time, stopping at the first that clears
/// [ratio] on every one; one that cannot be ends as white or black, whichever reads better.
pub fn readable_on(colour: &str, grounds: &[String], ratio: f64) -> String {
    let worst = |candidate: &str| grounds.iter().map(|ground| contrast(candidate, ground)).fold(f64::INFINITY, f64::min);
    if grounds.is_empty() || worst(colour) >= ratio {
        return colour.to_string();
    }
    let mean = grounds.iter().map(|ground| luminance(ground)).sum::<f64>() / grounds.len() as f64;
    // The luminance black and white are equally far from, by contrast.
    let lighter = mean < 0.179;
    let lch = to_lch(colour);
    let mut l = lch.l;
    while (0.0..=1.0).contains(&l) {
        let candidate = from_lch(Lch { l, ..lch });
        if worst(&candidate) >= ratio {
            return candidate;
        }
        l += if lighter { 0.01 } else { -0.01 };
    }
    if worst("#ffffff") >= worst("#000000") { "#ffffff".into() } else { "#000000".into() }
}

/// The colour as paint: red, green, blue and alpha out of 255. Black for what cannot be read.
pub fn rgba(colour: &str) -> [u8; 4] {
    let Some(([r, g, b], alpha)) = parse(colour) else { return [0, 0, 0, 255] };
    [r as u8, g as u8, b as u8, crate::stats::clock::js_round(alpha * 255.0) as u8]
}

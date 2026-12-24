//! Cover glass's sky, by day and by night (the phone's coverGlass.ts, CoverHues.kt and
//! SkyPatternView.kt): glass over a sky made of the colours of the record that is
//! on, the colours laid out as a mesh, a few soft pools from the corners and the middle melting
//! into each other, and over it two or three beams of light leaning across and two or three
//! ribbons of silk sweeping across its lower half. Only the sky is the cover's; the glass, the ink
//! and the accent are the same whatever plays (the theme's exported palette), so a new record
//! changes the sky and nothing else.
//!
//! The colours are the cover's own: each family of colour on it ([hues_of], read from its
//! colourful pixels) at its own hue and as colourful as it is there, light by day and deep by
//! night. With nothing playing, the last record's sky stays ([Kept]); before there has been one,
//! a sky of its own ([NO_COVER]). Held to the phone's own skies (data/cover-sky.json).

use crate::colour::{Lch, contrast, from_lch, parse, to_hex, with_alpha};
use crate::discover::chance::seeded_random;

/// A family of colour on a cover: its hue in degrees, how colourful its pixels are on the whole
/// (OKLCH's chroma), and its share of the cover's colour (CoverHue).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hue {
    pub hue: f64,
    pub chroma: f64,
    pub weight: f64,
}

/// Where the pools of colour are, in per cent across and down, the strongest family first.
const POOLS: [(u32, u32); 5] = [(10, 8), (95, 30), (12, 62), (90, 90), (50, 45)];
/// How light each pool is, by day and by night, as OKLCH counts it.
const DAY: [f64; 5] = [0.84, 0.88, 0.82, 0.9, 0.86];
const NIGHT: [f64; 5] = [0.3, 0.25, 0.34, 0.22, 0.28];
/// How colourful a pool is at the least where the cover has some colour, and at the most.
const LEAST: (f64, f64) = (0.045, 0.05);
const MOST: (f64, f64) = (0.12, 0.11);
/// How far a pool reaches, as a share of the way to the screen's farthest corner.
const REACH: u32 = 58;
/// The sky before any record has been heard: ice blue and lilac by day, teal and violet by night.
pub const NO_COVER: [Hue; 2] = [Hue { hue: 250., chroma: 0.07, weight: 0.6 }, Hue { hue: 320., chroma: 0.06, weight: 0.4 }];

/// How colourful a pool is: the cover's own, a little more where it has little, never past the ceiling.
fn strength(chroma: f64, day: bool) -> f64 {
    let (least, most) = if day { (LEAST.0, MOST.0) } else { (LEAST.1, MOST.1) };
    chroma.max(least).min(most)
}

/// A beam of light leaning across the sky: where it starts across and how wide, as shares of
/// the sky, its lean in degrees, its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Beam {
    pub at: f64,
    pub width: f64,
    pub lean: f64,
    pub colour: String,
}

/// A ribbon of silk sweeping across the sky (SkyRibbon): where its top is down the sky, how far
/// it rises across it, how it swells and how many waves, how deep, its two colours and its edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Ribbon {
    pub at: f64,
    pub rise: f64,
    pub swell: f64,
    pub waves: f64,
    pub phase: f64,
    pub depth: f64,
    pub from: String,
    pub to: String,
    pub edge: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pattern {
    pub beams: Vec<Beam>,
    pub ribbons: Vec<Ribbon>,
}

/// A sky as it is drawn: the mesh (CSS layers, the first on top) and the beams and ribbons over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    pub backdrop: Vec<String>,
    pub pattern: Pattern,
}

const BEAMS: [usize; 2] = [2, 3];
const RIBBONS: [usize; 2] = [2, 3];
/// How they are coloured, by day and by night: how light, how strong.
const BEAM: [(f64, f64); 2] = [(0.97, 0.2), (0.5, 0.16)];
const RIBBON: [(f64, f64); 2] = [(0.95, 0.55), (0.44, 0.6)];
const RIBBON_EDGE_DAY: &str = "#ffffffb3";
const RIBBON_EDGE_NIGHT: (f64, f64) = (0.75, 0.55);
const MORE_COLOUR: f64 = 1.2;

fn between(random: &mut impl FnMut() -> f64, low: f64, high: f64) -> f64 {
    low + random() * (high - low)
}

/// The colour a shape takes from a family, light or deep as [l] says, a little more colourful.
fn shape_colour(family: Option<&Hue>, l: f64, day: bool) -> String {
    from_lch(Lch { l, c: family.map_or(0., |f| strength(f.chroma, day) * MORE_COLOUR), h: family.map_or(0., |f| f.hue) })
}

/// A number as JavaScript's toFixed(3) writes it.
fn fixed3(value: f64) -> String {
    format!("{value:.3}")
}

/// The beams and ribbons over the sky of [hues] (patternOf): drawn from a chance that is the
/// cover's own, the same album the same shapes.
pub fn pattern_of(hues: &[Hue], day: bool) -> Pattern {
    let seed = hues.iter().map(|f| format!("{}:{}", (f.hue + 0.5).floor(), fixed3(f.chroma))).collect::<Vec<_>>().join(",");
    let mut random = seeded_random(if seed.is_empty() { "grey" } else { &seed });
    let family_at = |at: usize| (!hues.is_empty()).then(|| &hues[at % hues.len()]);
    let (beam_l, beam_alpha) = BEAM[usize::from(!day)];
    let (ribbon_l, ribbon_alpha) = RIBBON[usize::from(!day)];
    // All the beams lean the same way, as light through one window does.
    let lean = between(&mut random, 18., 40.) * if random() < 0.5 { -1. } else { 1. };
    let count = if random() < 0.5 { BEAMS[0] } else { BEAMS[1] };
    let beams = (0..count)
        .map(|at| Beam {
            at: between(&mut random, 0.1, 0.8),
            width: between(&mut random, 0.07, 0.2),
            lean,
            colour: with_alpha(&shape_colour(family_at(at), beam_l, day), beam_alpha),
        })
        .collect();
    // And the ribbons all rise or all fall, one over the next, each a little lower.
    let rise = between(&mut random, 0.05, 0.15) * if random() < 0.5 { -1. } else { 1. };
    let top = between(&mut random, 0.6, 0.68) + rise.min(0.);
    let waves = between(&mut random, 2., 3.4);
    let mut at = top;
    let count = if random() < 0.5 { RIBBONS[0] } else { RIBBONS[1] };
    let ribbons = (0..count)
        .map(|which| {
            let ribbon = Ribbon {
                at,
                rise,
                swell: between(&mut random, 0.035, 0.075),
                waves,
                phase: between(&mut random, 0., std::f64::consts::PI * 2.),
                depth: between(&mut random, 0.04, 0.1),
                from: with_alpha(&shape_colour(family_at(which), ribbon_l, day), ribbon_alpha),
                to: with_alpha(&shape_colour(family_at(which + 1), ribbon_l, day), ribbon_alpha),
                edge: if day {
                    RIBBON_EDGE_DAY.to_string()
                } else {
                    with_alpha(&shape_colour(family_at(which), RIBBON_EDGE_NIGHT.0, day), RIBBON_EDGE_NIGHT.1)
                },
            };
            at += between(&mut random, 0.07, 0.09);
            ribbon
        })
        .collect();
    Pattern { beams, ribbons }
}

/// The page under every sky, light by day and deep by night, of no colour.
fn base_of(day: bool) -> String {
    from_lch(Lch { l: if day { 0.95 } else { 0.15 }, c: 0., h: 0. })
}

/// The sky of [hues]: a pool of each family, the families taken round again where there are
/// fewer than pools, over the page; plain, each pool one of the cover's main families lifted to
/// be read on ([palette], the theme's own).
fn mesh_of(hues: &[Hue], day: bool, plain: Option<&Palette>) -> Vec<String> {
    let base = base_of(day);
    let mut layers: Vec<String> = POOLS
        .iter()
        .enumerate()
        .map(|(at, (x, y))| {
            let colour = match plain {
                Some(palette) => plain_pool_colour(hues, at, day, palette),
                None => pool_colour(hues, at, day),
            };
            format!(
                "radial-gradient(circle at {x}% {y}%, {} 0%, {} {REACH}%)",
                with_alpha(&colour, 0.92),
                with_alpha(&colour, 0.)
            )
        })
        .collect();
    layers.push(format!("linear-gradient(180deg, {base} 0%, {base} 100%)"));
    layers
}

fn pool_colour(hues: &[Hue], at: usize, day: bool) -> String {
    let l = if day { DAY[at] } else { NIGHT[at] };
    match hues.get(at % hues.len().max(1)).filter(|_| !hues.is_empty()) {
        Some(family) => from_lch(Lch { l, c: strength(family.chroma, day), h: family.hue }),
        None => from_lch(Lch { l, c: 0., h: 0. }),
    }
}

/// The sky of [hues], by day or by night: the one part of Cover glass the cover changes.
pub fn cover_sky_of(hues: &[Hue], day: bool) -> Sky {
    Sky { backdrop: mesh_of(hues, day, None), pattern: pattern_of(hues, day) }
}

/// The colours of a palette a plain sky is read under: its page and its writing.
pub struct Palette {
    pub bg: String,
    /// text, textSecondary, textMuted, textFaint, accent (plainSky.ts INK).
    pub ink: Vec<String>,
}

/// How much of a cover a family has to be to have a pool of a plain sky.
const PLAIN_SHARE: f64 = 0.15;
/// Which of the cover's families each pool of a plain sky is: the strongest takes most of them.
const PLAIN_POOLS: [usize; 5] = [0, 1, 0, 1, 0];
/// How far apart the writing and each colour of a plain page are kept (plainSky.ts READ_AT).
const READ_AT: f64 = 4.6;

fn plain_pool_colour(hues: &[Hue], at: usize, day: bool, palette: &Palette) -> String {
    let mut main: Vec<&Hue> = hues.iter().filter(|f| f.weight >= PLAIN_SHARE).collect();
    main.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    let families: Vec<&Hue> = if main.is_empty() { hues.iter().take(1).collect() } else { main };
    let family = families.get(PLAIN_POOLS[at].min(families.len().saturating_sub(1)));
    let l = if day { (DAY[at] + 0.05).min(0.95) } else { NIGHT[at] * 0.75 };
    let colour = from_lch(match family {
        Some(f) => Lch { l, c: strength(f.chroma, day), h: f.hue },
        None => Lch { l, c: 0., h: 0. },
    });
    lifted_to_read(palette, &colour)
}

/// [wash] laid over [ground] (effects.ts `laid`).
fn laid(wash: &str, ground: &str) -> String {
    let (Some((top, alpha)), Some((under, _))) = (parse(wash), parse(ground)) else { return ground.to_string() };
    to_hex([0, 1, 2].map(|i| top[i] * alpha + under[i] * (1. - alpha)))
}

/// A colour of a plain page lifted to be read on: as little of the page's own colour laid over
/// it as lets every level of writing be read on it (plainSky.ts `liftedToRead`).
fn lifted_to_read(palette: &Palette, colour: &str) -> String {
    for step in 0..=20 {
        let ground = laid(&with_alpha(&palette.bg, f64::from(step) / 20.), colour);
        if palette.ink.iter().all(|ink| contrast(ink, &ground) >= READ_AT) {
            return ground;
        }
    }
    palette.bg.clone()
}

/// The sky of [hues] drawn plain, for the plain background of glass: a mesh of the cover's main
/// colours alone, without the beams and ribbons (plainSkyOf).
pub fn plain_sky_of(hues: &[Hue], day: bool, palette: &Palette) -> Sky {
    Sky { backdrop: mesh_of(hues, day, Some(palette)), pattern: Pattern::default() }
}

/// The record whose sky stays while nothing is playing (huesFor): the cover's hues where there
/// is a cover, the last record's where there is none, a sky of its own before there has been one.
#[derive(Default)]
pub struct Kept {
    last: Option<Vec<Hue>>,
}

impl Kept {
    pub fn hues_for(&mut self, hues: Option<Vec<Hue>>) -> Vec<Hue> {
        if let Some(hues) = hues {
            self.last = Some(hues.clone());
            return hues;
        }
        self.last.clone().unwrap_or_else(|| NO_COVER.to_vec())
    }
}

/// How colourful a pixel has to be to be counted: below it, a grey (CoverHues.GREY).
const GREY: f64 = 0.025;
/// How far round the wheel one family is from another, in degrees.
const APART: f64 = 25.;
/// The most families answered.
const MOST_FAMILIES: usize = 4;
const BINS: usize = 18;

/// The families of colour a cover's [pixels] (RGB) hold, most telling first (CoverHues.of): only
/// the colourful pixels counted, each by how colourful it is, so that a black and white cover with
/// a little red is the red; a wholly grey cover has none. Hues within [APART] degrees of a stronger
/// family's are that family.
pub fn hues_of(pixels: impl IntoIterator<Item = [u8; 3]>) -> Vec<Hue> {
    let (mut weight, mut chroma, mut x, mut y) = ([0f64; BINS], [0f64; BINS], [0f64; BINS], [0f64; BINS]);
    let mut total = 0.;
    for pixel in pixels {
        let (c, h) = chroma_hue(pixel);
        if c < GREY {
            continue;
        }
        let bin = ((h / (360. / BINS as f64)) as usize).min(BINS - 1);
        weight[bin] += c;
        chroma[bin] += c * c;
        x[bin] += h.to_radians().cos() * c;
        y[bin] += h.to_radians().sin() * c;
        total += c;
    }
    if total <= 0. {
        return Vec::new();
    }
    let mut found: Vec<Hue> = (0..BINS)
        .filter(|&bin| weight[bin] > 0.)
        .map(|bin| Hue { hue: (y[bin].atan2(x[bin]).to_degrees() + 360.) % 360., chroma: chroma[bin] / weight[bin], weight: weight[bin] / total })
        .collect();
    found.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Hue> = Vec::new();
    for family in found {
        if out.iter().all(|kept| apart(kept.hue, family.hue) > APART) {
            out.push(family);
        }
        if out.len() >= MOST_FAMILIES {
            break;
        }
    }
    out
}

/// How far apart two hues are on a wheel that joins up at three hundred and sixty.
fn apart(a: f64, b: f64) -> f64 {
    let gap = (a - b).abs() % 360.;
    if gap > 180. { 360. - gap } else { gap }
}

/// A pixel's chroma and hue in OKLCH.
fn chroma_hue(pixel: [u8; 3]) -> (f64, f64) {
    let lch = crate::colour::to_lch(&to_hex(pixel.map(f64::from)));
    (lch.c, lch.h)
}

/// The beams and ribbons drawn over a sky [width] by [height] pixels, [density] of them a point
/// (SkyPatternView): RGBA, premultiplied, for the window to lay over the mesh; drawn again only
/// when the pattern or the size changes.
pub fn pattern_pixels(pattern: &Pattern, width: u32, height: u32, density: f32) -> Option<Vec<u8>> {
    use crate::recap::draw::paint::linear;
    use skia_safe::{AlphaType, Color, ColorType, ImageInfo, Paint, PaintCap, PaintJoin, PaintStyle, PathBuilder, Point, Rect};
    let (w, h) = (width as f32, height as f32);
    let mut surface = skia_safe::surfaces::raster_n32_premul((width as i32, height as i32))?;
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    let colour = |css: &str| {
        let [r, g, b, a] = crate::colour::rgba(css);
        Color::from_argb(a, r, g, b)
    };
    // A band leaning across the whole sky, fading out at either side so that it has no edge.
    for beam in &pattern.beams {
        let left = beam.at as f32 * w;
        let right = left + beam.width as f32 * w;
        let middle = (left + right) / 2.;
        let reach = w.hypot(h);
        let solid = colour(&beam.colour);
        let clear = solid.with_a(0);
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_shader(linear((Point::new(left, 0.), Point::new(right, 0.)), &[clear, solid, solid, clear], Some(&[0., 0.35, 0.65, 1.])));
        canvas.save();
        canvas.rotate(beam.lean as f32, Some(Point::new(middle, h / 2.)));
        canvas.draw_rect(Rect::from_ltrb(left, h / 2. - reach, right, h / 2. + reach), &fill);
        canvas.restore();
    }
    const STRIPS: usize = 16;
    const STEPS: usize = 64;
    const GLOW: f32 = 0.3;
    for ribbon in &pattern.ribbons {
        let top_of = |t: f32| (ribbon.at as f32 - ribbon.rise as f32 * t + ribbon.swell as f32 * (t * ribbon.waves as f32 + ribbon.phase as f32).sin()) * h;
        let depth_of = |t: f32| ribbon.depth as f32 * (0.6 + 0.4 * (t * 3. + ribbon.phase as f32).sin()) * h;
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_shader(linear((Point::new(0., 0.), Point::new(w, 0.)), &[colour(&ribbon.from), colour(&ribbon.to)], None));
        // Laid as thin strips, one under the other, each fainter: silk lit along its top.
        for strip in 0..STRIPS {
            let upper = strip as f32 / STRIPS as f32;
            let lower = (strip + 1) as f32 / STRIPS as f32;
            let mut path = PathBuilder::new();
            for step in 0..=STEPS {
                let t = step as f32 / STEPS as f32;
                let y = top_of(t) + depth_of(t) * upper;
                if step == 0 { path.move_to((t * w, y)) } else { path.line_to((t * w, y)) };
            }
            for step in (0..=STEPS).rev() {
                let t = step as f32 / STEPS as f32;
                // A hair further down than the next strip's top, so that no seam shows.
                path.line_to((t * w, top_of(t) + depth_of(t) * lower + 0.5));
            }
            path.close();
            fill.set_alpha_f(1. - (strip as f32 + 0.5) / STRIPS as f32);
            canvas.draw_path(&path.detach(), &fill);
        }
        // The hairline of light along its top, with a little glow round it.
        let mut path = PathBuilder::new();
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            if step == 0 { path.move_to((t * w, top_of(t))) } else { path.line_to((t * w, top_of(t))) };
        }
        let path = path.detach();
        let edge = colour(&ribbon.edge);
        let mut line = Paint::default();
        line.set_anti_alias(true);
        line.set_style(PaintStyle::Stroke);
        line.set_stroke_cap(PaintCap::Round);
        line.set_stroke_join(PaintJoin::Round);
        line.set_color(edge.with_a((f32::from(edge.a()) * GLOW) as u8));
        line.set_stroke_width(3. * density);
        canvas.draw_path(&path, &line);
        line.set_color(edge);
        line.set_stroke_width(density);
        canvas.draw_path(&path, &line);
    }
    let info = ImageInfo::new((width as i32, height as i32), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    surface.read_pixels(&info, &mut pixels, (width * 4) as usize, (0, 0)).then_some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hues_in(value: &serde_json::Value) -> Vec<Hue> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|f| Hue { hue: f["hue"].as_f64().unwrap(), chroma: f["chroma"].as_f64().unwrap(), weight: f["weight"].as_f64().unwrap() })
            .collect()
    }

    fn strings(value: &serde_json::Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
    }

    /// The phone's own skies of a few covers, by day and by night, and drawn plain
    /// (scripts/export-phone.mjs, coverSkyOf, plainSkyOf).
    #[test]
    fn makes_the_skies_the_phone_makes() {
        let phone: serde_json::Value = serde_json::from_str(include_str!("../data/cover-sky.json")).unwrap();
        for case in phone["skies"].as_array().unwrap() {
            let hues = hues_in(&case["hues"]);
            let day = case["day"].as_bool().unwrap();
            let sky = cover_sky_of(&hues, day);
            assert_eq!(sky.backdrop, strings(&case["sky"]["backdrop"]), "{case}");
            let pattern = &case["sky"]["pattern"];
            let near = |a: f64, b: &serde_json::Value| (a - b.as_f64().unwrap()).abs() < 1e-9;
            let beams = pattern["beams"].as_array().unwrap();
            assert_eq!(sky.pattern.beams.len(), beams.len(), "{case}");
            for (ours, theirs) in sky.pattern.beams.iter().zip(beams) {
                assert!(near(ours.at, &theirs["at"]) && near(ours.width, &theirs["width"]) && near(ours.lean, &theirs["lean"]), "{case}");
                assert_eq!(ours.colour, theirs["colour"].as_str().unwrap());
            }
            let ribbons = pattern["ribbons"].as_array().unwrap();
            assert_eq!(sky.pattern.ribbons.len(), ribbons.len(), "{case}");
            for (ours, theirs) in sky.pattern.ribbons.iter().zip(ribbons) {
                for (a, key) in [(ours.at, "at"), (ours.rise, "rise"), (ours.swell, "swell"), (ours.waves, "waves"), (ours.phase, "phase"), (ours.depth, "depth")] {
                    assert!(near(a, &theirs[key]), "{key}: {case}");
                }
                assert_eq!([&ours.from, &ours.to, &ours.edge], [theirs["from"].as_str().unwrap(), theirs["to"].as_str().unwrap(), theirs["edge"].as_str().unwrap()]);
            }
            let palette = &case["palette"];
            let palette = Palette { bg: palette["bg"].as_str().unwrap().to_string(), ink: strings(&palette["ink"]) };
            assert_eq!(plain_sky_of(&hues, day, &palette).backdrop, strings(&case["plain"]), "plain: {case}");
        }
    }

    #[test]
    fn a_grey_cover_has_no_colour_and_a_little_red_is_red() {
        let grey: Vec<[u8; 3]> = (0..=255).map(|v| [v, v, v]).collect();
        assert!(hues_of(grey.clone()).is_empty());
        let mut some_red = grey;
        some_red.extend(std::iter::repeat_n([200, 30, 30], 20));
        let hues = hues_of(some_red);
        assert_eq!(hues.len(), 1);
        assert!(hues[0].hue < 40. && hues[0].weight == 1., "{hues:?}");
        // Two colours far apart round the wheel are two families, the more of the two first.
        let two: Vec<[u8; 3]> = std::iter::repeat_n([30, 60, 220], 30).chain(std::iter::repeat_n([220, 200, 40], 10)).collect();
        let hues = hues_of(two);
        assert_eq!(hues.len(), 2);
        assert!(hues[0].weight > hues[1].weight);
    }

    #[test]
    fn the_last_record_stays_while_nothing_plays() {
        let mut kept = Kept::default();
        assert_eq!(kept.hues_for(None), NO_COVER.to_vec());
        let red = vec![Hue { hue: 30., chroma: 0.1, weight: 1. }];
        assert_eq!(kept.hues_for(Some(red.clone())), red);
        assert_eq!(kept.hues_for(None), red);
    }

    #[test]
    fn draws_the_beams_and_ribbons() {
        let sky = cover_sky_of(&NO_COVER, false);
        let pixels = pattern_pixels(&sky.pattern, 300, 200, 1.).unwrap();
        assert!(pixels.chunks_exact(4).any(|p| p[3] > 0), "nothing drawn");
    }
}

//! The colours a cover is mostly made of, for a recap card to be drawn in: the phone's
//! CoverColour.kt, and under it AndroidX Palette's quantiser (ColorCutQuantizer: a histogram of
//! 15-bit colours, the near-black, near-white and the red line left out, boxes cut at their
//! median along their longest side, the largest first, until there are 24), ported, since the
//! phone's stops are made from its swatches. Hue and saturation are Skia's own (SkRGBToHSV,
//! SkHSVToColor), which Android's Color calls.

use image::DynamicImage;
use image::imageops::FilterType;
use skia_safe::{HSV, RGB};

/// How wide the copy read for its colours is (SAMPLE): only the colours are wanted.
const SAMPLE: u32 = 96;
/// Kept away from both ends: a stop at pure black or white is not a colour.
const DARKEST: f32 = 0.14;
const LIGHTEST: f32 = 0.72;
/// Palette's own: the area a picture is brought down to, and how many colours are asked for.
const RESIZE_AREA: u32 = 112 * 112;
const MAXIMUM_COLOURS: usize = 24;

/// Three stops, dark to light, sharing the cover's hue (CoverColour.of): none where the picture
/// cannot be read. A paper sleeve standing in for a cover ([sleeve]) is read by its label alone,
/// the rest of it being paper, which is no colour.
pub fn stops_of(picture: &DynamicImage, sleeve: bool) -> Option<[String; 3]> {
    reading_of(picture, sleeve).map(|(stops, _)| stops)
}

/// The stops and the cover's leading colour as it was found, before it was made a stop
/// (CoverColour.Reading's `main`: the colour the cover reads as on the whole, which the player's
/// oscilloscope is drawn in, src/face/music).
pub fn reading_of(picture: &DynamicImage, sleeve: bool) -> Option<([String; 3], String)> {
    let mut read = sampled(picture, sleeve)?;
    // Palette brings a larger picture down to its area, without filtering (createScaledBitmap).
    let area = read.width() * read.height();
    if area > RESIZE_AREA {
        let ratio = (f64::from(RESIZE_AREA) / f64::from(area)).sqrt();
        let (w, h) = ((f64::from(read.width()) * ratio).ceil() as u32, (f64::from(read.height()) * ratio).ceil() as u32);
        read = read.resize_exact(w, h, FilterType::Nearest);
    }
    let pixels: Vec<[u8; 3]> = read.to_rgb8().pixels().map(|p| p.0).collect();
    let swatches = quantize(&pixels, MAXIMUM_COLOURS);
    stops_from(&swatches)
}

/// The stops from Palette's swatches, as CoverColour.read makes them: the two colours that
/// carry the cover, plentiful and colourful together, the second far enough round the wheel.
fn stops_from(swatches: &[Swatch]) -> Option<([String; 3], String)> {
    let busiest = swatches.iter().map(|s| s.population).max()?;
    let mut worth: Vec<&Swatch> = swatches.iter().filter(|s| f64::from(s.population) >= f64::from(busiest) * 0.04).collect();
    let weight = |s: &Swatch| f64::from(s.population) * (f64::from(hsv(s.rgb).s) + 0.25);
    worth.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    let first = *worth.first()?;
    let hue_a = hsv(first.rgb).h;
    let second = worth.iter().skip(1).find(|s| apart(hsv(s.rgb).h, hue_a) >= 35.0);
    let hue_b = second.map_or(hue_a + 22.0, |s| hsv(s.rgb).h);
    let sat_a = hsv(first.rgb).s.clamp(0.45, 0.95);
    let sat_b = second.map_or(sat_a, |s| hsv(s.rgb).s).clamp(0.45, 0.95);
    let main = format!("#{:02X}{:02X}{:02X}", first.rgb[0], first.rgb[1], first.rgb[2]);
    Some(([shade(hue_a, sat_a * 0.9, DARKEST), shade(hue_a, sat_a, (DARKEST + LIGHTEST) / 2.0), shade(hue_b, sat_b, LIGHTEST)], main))
}

fn hsv(rgb: [u8; 3]) -> HSV {
    RGB { r: rgb[0], g: rgb[1], b: rgb[2] }.to_hsv()
}

/// How far apart two hues are on a wheel that joins up at three hundred and sixty.
fn apart(a: f32, b: f32) -> f32 {
    let gap = (a - b).abs() % 360.0;
    if gap > 180.0 { 360.0 - gap } else { gap }
}

/// A hue at a lightness, mixed towards black from the full colour (shade).
fn shade(hue: f32, saturation: f32, lightness: f32) -> String {
    let colour = HSV { h: ((hue % 360.0) + 360.0) % 360.0, s: saturation, v: 1.0 }.to_color(255);
    let part = |channel: u8| ((f32::from(channel) * lightness) as i32).clamp(0, 255);
    format!("#{:02X}{:02X}{:02X}", part(colour.r()), part(colour.g()), part(colour.b()))
}

/// A colour Palette found and how many pixels it stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Swatch {
    rgb: [u8; 3],
    population: u32,
}

const WORD: u32 = 5;
const MASK: u32 = (1 << WORD) - 1;

fn red(colour: u32) -> u32 {
    (colour >> (WORD + WORD)) & MASK
}
fn green(colour: u32) -> u32 {
    (colour >> WORD) & MASK
}
fn blue(colour: u32) -> u32 {
    colour & MASK
}

fn width(value: u32, from: u32, to: u32) -> u32 {
    let moved = if to > from { value << (to - from) } else { value >> (from - to) };
    moved & ((1 << to) - 1)
}

fn to_888(colour: u32) -> [u8; 3] {
    [red(colour), green(colour), blue(colour)].map(|c| width(c, WORD, 8) as u8)
}

/// Palette's DEFAULT_FILTER: not near white, not near black, not on the red line of skin.
fn ignored(rgb: [u8; 3]) -> bool {
    let [h, s, l] = hsl(rgb);
    l >= 0.95 || l <= 0.05 || ((10.0..=37.0).contains(&h) && s <= 0.82)
}

/// ColorUtils.RGBToHSL.
fn hsl([r, g, b]: [u8; 3]) -> [f32; 3] {
    let (rf, gf, bf) = (f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0);
    let max = rf.max(gf.max(bf));
    let min = rf.min(gf.min(bf));
    let delta = max - min;
    let l = (max + min) / 2.0;
    let (mut h, s) = if max == min {
        (0.0, 0.0)
    } else {
        let h = if max == rf {
            ((gf - bf) / delta) % 6.0
        } else if max == gf {
            ((bf - rf) / delta) + 2.0
        } else {
            ((rf - gf) / delta) + 4.0
        };
        (h, delta / (1.0 - (2.0 * l - 1.0).abs()))
    };
    h = (h * 60.0) % 360.0;
    if h < 0.0 {
        h += 360.0;
    }
    [h.clamp(0.0, 360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0)]
}

/// A box of the colour space, over a run of the distinct colours (Vbox).
#[derive(Clone, Copy)]
struct Vbox {
    lower: usize,
    upper: usize,
    population: u32,
    min: [u32; 3],
    max: [u32; 3],
}

impl Vbox {
    fn new(lower: usize, upper: usize, colours: &[u32], histogram: &[u32]) -> Vbox {
        let mut vbox = Vbox { lower, upper, population: 0, min: [0; 3], max: [0; 3] };
        vbox.fit(colours, histogram);
        vbox
    }

    fn volume(&self) -> i64 {
        (0..3).map(|i| i64::from(self.max[i]) - i64::from(self.min[i]) + 1).product()
    }

    fn can_split(&self) -> bool {
        self.upper > self.lower
    }

    fn fit(&mut self, colours: &[u32], histogram: &[u32]) {
        let (mut min, mut max, mut count) = ([u32::MAX; 3], [0u32; 3], 0);
        for &colour in &colours[self.lower..=self.upper] {
            count += histogram[colour as usize];
            for (i, c) in [red(colour), green(colour), blue(colour)].into_iter().enumerate() {
                max[i] = max[i].max(c);
                min[i] = min[i].min(c);
            }
        }
        (self.min, self.max, self.population) = (min, max, count);
    }

    /// Cut at the median of its longest side; this keeps the lower half, the upper is returned.
    fn split(&mut self, colours: &mut [u32], histogram: &[u32]) -> Vbox {
        let point = self.split_point(colours, histogram);
        let upper = Vbox::new(point + 1, self.upper, colours, histogram);
        self.upper = point;
        self.fit(colours, histogram);
        upper
    }

    fn split_point(&self, colours: &mut [u32], histogram: &[u32]) -> usize {
        let lengths = [0, 1, 2].map(|i| self.max[i] as i64 - self.min[i] as i64);
        let longest = if lengths[0] >= lengths[1] && lengths[0] >= lengths[2] {
            0
        } else if lengths[1] >= lengths[0] && lengths[1] >= lengths[2] {
            1
        } else {
            2
        };
        // Sorted by the longest side first, as Palette sorts by swapping it to the top.
        let key = |c: u32| match longest {
            0 => c,
            1 => (green(c) << (WORD + WORD)) | (red(c) << WORD) | blue(c),
            _ => (blue(c) << (WORD + WORD)) | (green(c) << WORD) | red(c),
        };
        colours[self.lower..=self.upper].sort_by_key(|&c| key(c));
        let middle = self.population / 2;
        let mut count = 0;
        for (i, &colour) in colours.iter().enumerate().take(self.upper + 1).skip(self.lower) {
            count += histogram[colour as usize];
            if count >= middle {
                return (self.upper - 1).min(i);
            }
        }
        self.lower
    }

    fn average(&self, colours: &[u32], histogram: &[u32]) -> Swatch {
        let (mut sums, mut total) = ([0u64; 3], 0u64);
        for &colour in &colours[self.lower..=self.upper] {
            let population = u64::from(histogram[colour as usize]);
            total += population;
            for (i, c) in [red(colour), green(colour), blue(colour)].into_iter().enumerate() {
                sums[i] += population * u64::from(c);
            }
        }
        let mean = sums.map(|sum| (sum as f32 / total as f32).round() as u32);
        Swatch { rgb: mean.map(|c| width(c, WORD, 8) as u8), population: total as u32 }
    }
}

/// Java's PriorityQueue, the largest box first, in its own heap order: which of two boxes of one
/// volume is cut first is the heap's to say, and the colours found depend on it.
struct Queue(Vec<Vbox>);

impl Queue {
    fn offer(&mut self, vbox: Vbox) {
        self.0.push(vbox);
        let mut at = self.0.len() - 1;
        while at > 0 {
            let parent = (at - 1) / 2;
            if self.0[at].volume() <= self.0[parent].volume() {
                break;
            }
            self.0.swap(at, parent);
            at = parent;
        }
    }

    fn poll(&mut self) -> Option<Vbox> {
        let last = self.0.pop()?;
        if self.0.is_empty() {
            return Some(last);
        }
        let top = std::mem::replace(&mut self.0[0], last);
        let (mut at, size) = (0, self.0.len());
        loop {
            let (left, right) = (2 * at + 1, 2 * at + 2);
            if left >= size {
                break;
            }
            let child = if right < size && self.0[right].volume() > self.0[left].volume() { right } else { left };
            if self.0[at].volume() >= self.0[child].volume() {
                break;
            }
            self.0.swap(at, child);
            at = child;
        }
        Some(top)
    }
}

/// Palette's ColorCutQuantizer over [pixels]: its swatches.
fn quantize(pixels: &[[u8; 3]], most: usize) -> Vec<Swatch> {
    let mut histogram = vec![0u32; 1 << (WORD * 3)];
    for &[r, g, b] in pixels {
        let quantized = (width(u32::from(r), 8, WORD) << (WORD + WORD)) | (width(u32::from(g), 8, WORD) << WORD) | width(u32::from(b), 8, WORD);
        histogram[quantized as usize] += 1;
    }
    for colour in 0..histogram.len() {
        if histogram[colour] > 0 && ignored(to_888(colour as u32)) {
            histogram[colour] = 0;
        }
    }
    let mut colours: Vec<u32> = (0..histogram.len() as u32).filter(|&c| histogram[c as usize] > 0).collect();
    if colours.len() <= most {
        return colours.iter().map(|&c| Swatch { rgb: to_888(c), population: histogram[c as usize] }).collect();
    }
    let mut queue = Queue(Vec::with_capacity(most));
    queue.offer(Vbox::new(0, colours.len() - 1, &colours, &histogram));
    while queue.0.len() < most {
        match queue.poll() {
            Some(mut vbox) if vbox.can_split() => {
                let upper = vbox.split(&mut colours, &histogram);
                queue.offer(upper);
                queue.offer(vbox);
            }
            // As Palette does, the box that cannot be cut is let go, not put back: it is not
            // among the swatches.
            _ => break,
        }
    }
    queue.0.iter().map(|vbox| vbox.average(&colours, &histogram)).filter(|swatch| !ignored(swatch.rgb)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of two colours comes out in them: the stops' hue that of the most of it, the
    /// lightest that of the other, dark to light.
    #[test]
    fn reads_a_covers_two_colours() {
        let mut pixels = vec![[200u8, 30, 40]; 3000];
        pixels.extend(vec![[30u8, 60, 220]; 1500]);
        pixels.extend(vec![[250u8, 250, 250]; 2000]);
        let swatches = quantize(&pixels, MAXIMUM_COLOURS);
        assert_eq!(swatches.len(), 2, "white is left out");
        let (stops, main) = stops_from(&swatches).unwrap();
        // The leading colour as it was found: the red, the most of the cover.
        assert_eq!(main, "#C81828");
        let hue = |colour: &str| {
            let (rgb, _) = crate::recap::colour::parse(colour).unwrap();
            hsv(rgb.map(|c| c as u8)).h
        };
        assert!(apart(hue(&stops[0]), 355.0) < 8.0, "{stops:?}");
        assert!(apart(hue(&stops[2]), 228.0) < 8.0, "{stops:?}");
        let light = |colour: &str| crate::recap::colour::luminance(colour);
        assert!(light(&stops[0]) < light(&stops[1]));
    }

    /// Many colours are cut down to the most asked for.
    #[test]
    fn cuts_many_colours_down() {
        let pixels: Vec<[u8; 3]> = (0..20000u32).map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i * 29 % 256) as u8]).collect();
        let swatches = quantize(&pixels, MAXIMUM_COLOURS);
        assert!(swatches.len() <= MAXIMUM_COLOURS && swatches.len() > 10, "{}", swatches.len());
    }
}

/// The copy the phone reads a cover's colours from (CoverColour.sample): subsampled by a power of
/// two to no less than [SAMPLE] across; a paper sleeve by its label alone.
fn sampled(picture: &DynamicImage, sleeve: bool) -> Option<DynamicImage> {
    let widest = picture.width().max(picture.height());
    if widest == 0 {
        return None;
    }
    // As the phone's decoder subsamples: by a power of two, to no less than the sample's width.
    let mut step = 1;
    while widest / (step * 2) >= SAMPLE {
        step *= 2;
    }
    let mut read = picture.resize_exact((picture.width() / step).max(1), (picture.height() / step).max(1), FilterType::Triangle);
    if sleeve {
        let side = ((read.width().min(read.height()) as f32 * 0.3) as u32).max(1);
        read = read.crop_imm((read.width() - side) / 2, (read.height() - side) / 2, side, side);
    }
    Some(read)
}

/// The colour a cover shows most of, `#RRGGBB` (CoverHues.dominant): what
/// moves with the music is drawn in it, where the leading swatch ([reading_of]'s `main`) was grey
/// for one colourful cover in five, a field of black or white outweighing the colour on it. None
/// for a cover all but colourless.
pub fn dominant_of(picture: &DynamicImage, sleeve: bool) -> Option<String> {
    let read = sampled(picture, sleeve)?;
    let pixels: Vec<[u8; 3]> = read.to_rgb8().pixels().map(|p| p.0).collect();
    dominant(&pixels).map(|rgb| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
}

/// How many slices of the wheel [dominant] counts in (fifteen degrees each); how colourful, and
/// between what darkness and lightness, a pixel is to be counted; how much may be grey.
const HUE_BINS: usize = 24;
const LEAST_CHROMA: f64 = 0.045;
const DOMINANT_DARKEST: f64 = 0.18;
const DOMINANT_LIGHTEST: f64 = 0.97;
const MOST_GREY: f64 = 0.96;

fn linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// A pixel in OKLab: lightness, a, b.
fn oklab([r, g, b]: [u8; 3]) -> [f64; 3] {
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}

/// The colour [pixels] show most of (CoverHues.dominant): each colourful pixel counted once in
/// its slice of the wheel, the slices smoothed with half of each neighbour, and of the fullest
/// with its two neighbours the hue they lean to, their middle chroma and middle lightness.
pub fn dominant(pixels: &[[u8; 3]]) -> Option<[u8; 3]> {
    if pixels.is_empty() {
        return None;
    }
    let mut count = [0usize; HUE_BINS];
    let mut kept: Vec<(usize, [f64; 3])> = Vec::new();
    for pixel in pixels {
        let lab = oklab(*pixel);
        let c = lab[1].hypot(lab[2]);
        if c < LEAST_CHROMA || lab[0] <= DOMINANT_DARKEST || lab[0] >= DOMINANT_LIGHTEST {
            continue;
        }
        let h = (lab[2].atan2(lab[1]).to_degrees() + 360.) % 360.;
        let bin = ((h / (360. / HUE_BINS as f64)) as usize).min(HUE_BINS - 1);
        count[bin] += 1;
        kept.push((bin, lab));
    }
    if (kept.len() as f64) < pixels.len() as f64 * (1. - MOST_GREY) {
        return None;
    }
    let mut top = 0;
    let mut best = -1.;
    for bin in 0..HUE_BINS {
        let smooth = count[bin] as f64 + 0.5 * count[(bin + 1) % HUE_BINS] as f64 + 0.5 * count[(bin + HUE_BINS - 1) % HUE_BINS] as f64;
        if smooth > best {
            best = smooth;
            top = bin;
        }
    }
    let (mut sum_a, mut sum_b) = (0., 0.);
    let (mut chromas, mut lights) = (Vec::new(), Vec::new());
    for (bin, lab) in &kept {
        let gap = ((*bin + HUE_BINS + HUE_BINS / 2 - top) % HUE_BINS) as i64 - (HUE_BINS / 2) as i64;
        if gap.abs() > 1 {
            continue;
        }
        sum_a += lab[1];
        sum_b += lab[2];
        chromas.push(lab[1].hypot(lab[2]));
        lights.push(lab[0]);
    }
    let middle = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    Some(rgb_of(middle(&mut lights), middle(&mut chromas), sum_b.atan2(sum_a)))
}

/// [lightness], [chroma] and [hue] (radians) in OKLCH as sRGB, its chroma lowered until a screen
/// has the colour.
fn rgb_of(lightness: f64, chroma: f64, hue: f64) -> [u8; 3] {
    let gamma = |linear: f64| {
        let c = linear.clamp(0., 1.);
        let v = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1. / 2.4) - 0.055 };
        (v * 255.).round().clamp(0., 255.) as u8
    };
    let mut c = chroma;
    for round in 0..40 {
        let (a, bb) = (c * hue.cos(), c * hue.sin());
        let l = (lightness + 0.3963377774 * a + 0.2158037573 * bb).powi(3);
        let m = (lightness - 0.1055613458 * a - 0.0638541728 * bb).powi(3);
        let s = (lightness - 0.0894841775 * a - 1.291485548 * bb).powi(3);
        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;
        let fits = |v: f64| (-0.001..=1.001).contains(&v);
        if (fits(r) && fits(g) && fits(b)) || round == 39 {
            return [gamma(r), gamma(g), gamma(b)];
        }
        c *= 0.93;
    }
    [0, 0, 0]
}

#[cfg(test)]
mod dominant_tests {
    //! The phone's own (CoverHuesTest's "B").
    use super::*;

    fn many(rgb: u32, n: usize) -> Vec<[u8; 3]> {
        vec![[(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]; n]
    }

    fn hue_of(rgb: [u8; 3]) -> (f64, f64) {
        let lab = oklab(rgb);
        (lab[1].hypot(lab[2]), (lab[2].atan2(lab[1]).to_degrees() + 360.) % 360.)
    }

    #[test]
    fn a_cover_all_but_colourless_shows_no_colour() {
        let pixels = [many(0x000000, 500), many(0xFFFFFF, 480), many(0xD02020, 20)].concat();
        assert_eq!(dominant(&pixels), None);
    }

    #[test]
    fn a_field_of_black_and_white_does_not_make_the_colour_on_it_grey() {
        let pixels = [many(0x000000, 500), many(0xF0F0F0, 300), many(0xD02020, 200)].concat();
        let (chroma, hue) = hue_of(dominant(&pixels).unwrap());
        assert!((15.0..=40.0).contains(&hue), "a red, was {hue}");
        assert!(chroma > 0.12);
    }

    #[test]
    fn the_colour_seen_most_wins_over_a_stronger_one_seen_less() {
        let pixels = [many(0x3A5A8A, 600), many(0xFF1010, 250)].concat();
        let (_, hue) = hue_of(dominant(&pixels).unwrap());
        assert!((230.0..=275.0).contains(&hue), "a blue, was {hue}");
    }

    #[test]
    fn neighbouring_shades_are_one_colour() {
        let pixels = [many(0xE07020, 300), many(0xE08A20, 300), many(0x20A040, 400)].concat();
        let (_, hue) = hue_of(dominant(&pixels).unwrap());
        assert!((40.0..=80.0).contains(&hue), "an orange, was {hue}");
    }
}

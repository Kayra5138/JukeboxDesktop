//! What the phone's SpectrumExtras.kt keeps besides the bars, spokes, rings, glow and line, each
//! with what it remembers from one frame to the next: the spectrum as it has gone ([Waterfall]),
//! sparks thrown off the edge on the beats ([Sparks], drawn by Kotlin's own `Random(7)` so that
//! they fly as the phone's do), clouds of the cover's colours ([Aurora]). Held to the phone's own
//! code (data/spectrum.json `outputs`).

use crate::audio::spectrum::BANDS;
use crate::recap::draw::random::KotlinRandom;

/// How many steps of the waterfall are kept, and how long each is: some three seconds across.
pub const COLUMNS: usize = 96;
/// How many rings the phone's mesh round a record is cut into: here the ring is drawn round
/// exactly (see [Round]), which its four rings come near; kept to be held to the phone's.
#[cfg(any(test, feature = "testing"))]
pub const RINGS: usize = 4;
pub const STEP_SECONDS: f32 = 1. / 32.;
pub const MOST: usize = 220;
pub const CLOUDS: usize = 4;

/// The scale quiet to loud, `0xRRGGBB`, from [colour] (`0xRRGGBB`): its dark, its dim, itself, and
/// on towards white (SpectrumExtras' scaleOf: the spectrogram in the colour every
/// other motion takes from the cover, where it had a heat of its own, purple through to white).
pub fn scale_of(colour: u32) -> [u32; 6] {
    let channel = |shift: u32| (colour >> shift) & 0xff;
    let made = |of: &dyn Fn(u32) -> u32| (of(channel(16)) << 16) | (of(channel(8)) << 8) | of(channel(0));
    let shade = |by: f32| made(&|c| (c as f32 * by) as u32);
    let light = |by: f32| made(&|c| (c as f32 + (255 - c) as f32 * by) as u32);
    [shade(0.3), shade(0.6), colour & 0xff_ff_ff, light(0.3), light(0.6), light(0.88)]
}

fn cos(x: f32) -> f32 {
    f64::from(x).cos() as f32
}
fn sin(x: f32) -> f32 {
    f64::from(x).sin() as f32
}
fn exp(x: f32) -> f32 {
    f64::from(x).exp() as f32
}

/// A colour for how loud a pitch is, as `0xAARRGGBB`, along [heat] (scale_of): from nothing to
/// the scale's lightest, so that loud and quiet read apart (heatOf).
pub fn heat_of(heat: &[u32; 6], value: f32) -> u32 {
    let v = value.clamp(0., 1.);
    let alpha = (255. * (v * 1.8).min(1.)) as u32;
    let at = v * (heat.len() - 1) as f32;
    let low = (at as usize).min(heat.len() - 2);
    let share = at - low as f32;
    let (a, b) = (heat[low], heat[low + 1]);
    let mix = |shift: u32| {
        let (from, to) = (((a >> shift) & 0xff) as i32, ((b >> shift) & 0xff) as i32);
        ((from as f32 + (to - from) as f32 * share) as i32) as u32
    };
    (alpha << 24) | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// How much of each column shows round a record, oldest first: from a trace of it to the whole,
/// faster toward the end, as the trace on a radar's screen fades behind the sweep (AGE_FADE).
fn age_fade(column: usize) -> f32 {
    let young = column as f32 / (COLUMNS - 1) as f32;
    0.12 + 0.88 * young * young.sqrt()
}

/// The spectrum as it has gone, the newest at the right and the oldest leaving at the left, low
/// pitches at the foot: a picture a column at a time, the newest written at [next].
pub struct Waterfall {
    /// `0xAARRGGBB`, [BANDS] rows of [COLUMNS], the highest pitch the top row.
    picture: Vec<u32>,
    next: usize,
    stepped: f32,
    lit: bool,
    /// The scale its columns are written in, white's until it is tinted.
    heat: [u32; 6],
    tinted: u32,
}

impl Default for Waterfall {
    fn default() -> Waterfall {
        Waterfall { picture: vec![0; COLUMNS * BANDS], next: 0, stepped: 0., lit: false, heat: scale_of(0xff_ff_ff), tinted: 0xff_ff_ff }
    }
}

impl Waterfall {
    /// The colour its scale is made from (`0xRRGGBB`): the one the bars and the line are drawn
    /// in. A column already written keeps its colour and goes by in a few seconds.
    pub fn tint(&mut self, colour: u32) {
        let colour = colour & 0xff_ff_ff;
        if colour != self.tinted {
            self.tinted = colour;
            self.heat = scale_of(colour);
        }
    }

    pub fn showing(&self) -> bool {
        self.lit
    }

    /// Where the newest is to be written: changes at every step.
    pub fn next(&self) -> usize {
        self.next
    }

    /// A column for what is heard now, once enough time has passed for one; whether one was.
    pub fn settle(&mut self, bands: &[f32; BANDS], seconds: f32) -> bool {
        self.stepped += seconds;
        if self.stepped < STEP_SECONDS {
            return false;
        }
        self.stepped = 0.;
        let mut any = false;
        for (band, value) in bands.iter().enumerate() {
            any |= *value > 0.02;
            self.picture[(BANDS - 1 - band) * COLUMNS + self.next] = heat_of(&self.heat, *value);
        }
        self.next = (self.next + 1) % COLUMNS;
        // Shown while anything is left of what was heard.
        if any {
            self.lit = true;
        } else if self.next == 0 {
            self.lit = false;
        }
        true
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self) -> &[u32] {
        &self.picture
    }

    pub fn clear(&mut self) {
        self.picture.fill(0);
        self.lit = false;
    }

    /// The picture in the order it was heard in, oldest first, as the phone lays it down in two
    /// pieces; round a record each column the fainter the older it is ([aged]).
    pub fn ordered(&self, aged: bool) -> Vec<u32> {
        let mut out = vec![0; COLUMNS * BANDS];
        for row in 0..BANDS {
            for column in 0..COLUMNS {
                let pixel = self.picture[row * COLUMNS + (self.next + column) % COLUMNS];
                out[row * COLUMNS + column] = if aged {
                    let kept = ((pixel >> 24) as f32 * age_fade(column)) as u32;
                    (kept << 24) | (pixel & 0x00FF_FFFF)
                } else {
                    pixel
                };
            }
        }
        out
    }
}

/// The waterfall laid round a record's label as the phone's mesh lays it (drawBitmapMesh): the
/// newest at the top, the older going round clockwise from it, the low pitches inside, each step
/// and each pitch a block of its own (not smoothed). Which block of the picture each pixel of a
/// square [side] pixels across shows is worked out once for its size; each step only looks them
/// up.
pub struct Round {
    side: u32,
    inner: f32,
    outer: f32,
    blocks: Vec<u16>,
}

const NONE: u16 = u16::MAX;

impl Round {
    /// For a ring from [inner] to [outer] pixels from the middle of a square [side] across.
    pub fn new(side: u32, inner: f32, outer: f32) -> Round {
        let middle = side as f32 / 2.;
        let mut blocks = Vec::with_capacity((side * side) as usize);
        for y in 0..side {
            for x in 0..side {
                let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
                let r = dx.hypot(dy);
                if r < inner || r >= outer {
                    blocks.push(NONE);
                    continue;
                }
                // Round from the top, clockwise.
                let turn = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
                let column = ((turn * COLUMNS as f32) as usize).min(COLUMNS - 1);
                let row = (((outer - r) / (outer - inner) * BANDS as f32) as usize).min(BANDS - 1);
                blocks.push((row * COLUMNS + column) as u16);
            }
        }
        Round { side, inner, outer, blocks }
    }

    pub fn fits(&self, side: u32, inner: f32, outer: f32) -> bool {
        self.side == side && self.inner == inner && self.outer == outer
    }

    /// The picture, `0xAARRGGBB` oldest first, as RGBA pixels of the square.
    pub fn draw(&self, ordered: &[u32]) -> Vec<u8> {
        let mut out = vec![0u8; self.blocks.len() * 4];
        for (pixel, block) in out.chunks_exact_mut(4).zip(&self.blocks) {
            if *block != NONE {
                let argb = ordered[*block as usize];
                pixel.copy_from_slice(&[(argb >> 16) as u8, (argb >> 8) as u8, argb as u8, (argb >> 24) as u8]);
            }
        }
        out
    }

    pub fn side(&self) -> u32 {
        self.side
    }
}

/// The waterfall's columns as RGBA pixels, [COLUMNS] by [BANDS].
pub fn rgba(ordered: &[u32]) -> Vec<u8> {
    ordered.iter().flat_map(|argb| [(argb >> 16) as u8, (argb >> 8) as u8, *argb as u8, (argb >> 24) as u8]).collect()
}

/// A box: its left, top, right and bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Box {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Box {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
    pub fn centre_x(&self) -> f32 {
        (self.left + self.right) / 2.
    }
    pub fn centre_y(&self) -> f32 {
        (self.top + self.bottom) / 2.
    }
}

/// A spark: where it is, how it moves, how long it lives and has lived, how large it is.
#[derive(Clone, Copy, Debug)]
struct Spark {
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    life: f32,
    lived: f32,
    size: f32,
}

/// Sparks thrown off the edge of a shape on each beat, more for a harder one, drifting out and
/// fading; a few at a time besides while the top of the sound is bright.
pub struct Sparks {
    sparks: Vec<Spark>,
    owed: f32,
    random: KotlinRandom,
}

impl Default for Sparks {
    fn default() -> Sparks {
        Sparks { sparks: Vec::with_capacity(MOST), owed: 0., random: KotlinRandom::new(7) }
    }
}

/// A dot to draw: where, how large, how bright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
}

impl Sparks {
    pub fn showing(&self) -> bool {
        !self.sparks.is_empty()
    }

    /// On a step: [beat] how hard a beat came now, nought for none; [bright] how much is at the top.
    pub fn settle(&mut self, seconds: f32, beat: f32, bright: f32, shape: Box, round: bool) {
        // Slowing as they go.
        let drag = exp(-seconds * 1.4);
        self.sparks.retain_mut(|spark| {
            spark.lived += seconds;
            if spark.lived >= spark.life {
                return false;
            }
            spark.dx *= drag;
            spark.dy *= drag;
            spark.x += spark.dx * seconds;
            spark.y += spark.dy * seconds;
            true
        });
        if shape.width() <= 0. {
            return;
        }
        let mut thrown = (beat * 40.) as i32;
        self.owed += bright * bright * seconds * 45.;
        while self.owed >= 1. {
            thrown += 1;
            self.owed -= 1.;
        }
        for _ in 0..thrown {
            self.throw_one(shape, round, beat > 0.);
        }
    }

    fn throw_one(&mut self, shape: Box, round: bool, hard: bool) {
        if self.sparks.len() == MOST {
            return;
        }
        let random = &mut self.random;
        let angle = random.next_float() * 2. * std::f32::consts::PI;
        let (x, y, out_x, out_y);
        if round {
            (out_x, out_y) = (cos(angle), sin(angle));
            x = shape.centre_x() + out_x * shape.width() / 2.;
            y = shape.centre_y() + out_y * shape.height() / 2.;
        } else {
            // A point on the edge of the rectangle, leaving straight out of the side it is on.
            let (w, h) = (shape.width(), shape.height());
            let along = random.next_float() * 2. * (w + h);
            (x, y, out_x, out_y) = if along < w {
                (shape.left + along, shape.top, 0., -1.)
            } else if along < w + h {
                (shape.right, shape.top + along - w, 1., 0.)
            } else if along < w * 2. + h {
                (shape.right - (along - w - h), shape.bottom, 0., 1.)
            } else {
                (shape.left, shape.bottom - (along - w * 2. - h), -1., 0.)
            };
        }
        let speed = if hard { 90. + random.next_float() * 160. } else { 30. + random.next_float() * 50. };
        let spread = (random.next_float() - 0.5) * 0.9;
        let life = 0.7 + random.next_float() * 0.8;
        let size = 2. + random.next_float() * 2.5;
        self.sparks.push(Spark { x, y, dx: (out_x - out_y * spread) * speed, dy: (out_y + out_x * spread) * speed, life, lived: 0., size });
    }

    /// Each spark as it is drawn now.
    pub fn dots(&self) -> impl Iterator<Item = Dot> + '_ {
        self.sparks.iter().map(|spark| {
            let left = 1. - spark.lived / spark.life;
            Dot { x: spark.x, y: spark.y, radius: spark.size * (0.5 + left * 0.5), alpha: ((255. * left * left) as i32) as f32 / 255. }
        })
    }
}

/// Clouds of the cover's own colours behind everything, each swelling and brightening with a part
/// of the sound -- the low end, the middle, the top -- and drifting slowly about the cover.
#[derive(Default)]
pub struct Aurora {
    energy: [f32; CLOUDS],
    clock: f32,
}

impl Aurora {
    pub fn showing(&self) -> bool {
        self.energy.iter().any(|e| *e > 0.)
    }

    pub fn settle(&mut self, bands: &[f32; BANDS], seconds: f32) {
        self.clock += seconds;
        let each = BANDS / CLOUDS;
        for (cloud, energy) in self.energy.iter_mut().enumerate() {
            let target = bands[cloud * each..(cloud + 1) * each].iter().sum::<f32>() / each as f32;
            let now = *energy;
            *energy = if target > now { now + (target - now) * (seconds * 10.).min(1.) } else { target.max(now - seconds * 0.6) };
            if *energy < 0.004 {
                *energy = 0.;
            }
        }
    }

    /// Each cloud about [shape]: where its middle is, how far it reaches, how bright; none for a
    /// cloud with nothing in it.
    pub fn clouds(&self, shape: Box) -> [Option<Dot>; CLOUDS] {
        let base = shape.width().max(shape.height());
        std::array::from_fn(|cloud| {
            let e = self.energy[cloud];
            if e <= 0. {
                return None;
            }
            let c = cloud as f32;
            // Each about its own place round the cover, wandering slowly.
            let turn = self.clock * (0.11 + c * 0.037) + c * 1.7;
            Some(Dot {
                x: shape.centre_x() + cos(turn) * base * (0.35 + 0.12 * c),
                y: shape.centre_y() + sin(turn * 1.3) * base * (0.3 + 0.1 * c),
                radius: base * (0.65 + 0.5 * e) * (1. + 0.1 * c),
                alpha: ((235. * (e * 1.5).min(1.)) as i32) as f32 / 255.,
            })
        })
    }
}

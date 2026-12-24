//! The pane of Rainy glass drawn from its rain (the phone's RainView.kt, as `.local/drawn/
//! rain_window.py`, the agreed preview, draws it): the street through misted glass, and on it
//! drops, each a small lens showing the street turned over, in focus and a little brighter than
//! the mist round it, darker at its rim and lit at its top. In two passes, as the phone's:
//!
//! - every drop is added into a map of the water on the pane, a small picture of a drop stretched
//!   to its size ([sprite]), added rather than laid over (`Plus`): where two drops are near, their
//!   water adds up between them, the neck two drops meeting are joined by. The map keeps how deep
//!   the water is (alpha), which way its surface faces (red and green, as a share of the depth)
//!   and how big a drop it is part of (blue);
//! - one shader ([SOURCE], the phone's own SkSL) then draws the pane from the map: the misted
//!   street where there is no water, the street wiped clear where a drop has run, and in each
//!   drop the street from the other side of it.
//!
//! Here on the computer's processor (the phone draws it on its graphics chip, on a surface of its
//! own): the pane in square tiles of [TILE] pixels, each drawn again only when a drop has changed
//! in it, as on the phone (measured there: the pane drawn whole at every frame was the
//! whole screen through the shader). Each tile drawn is handed to the window as a picture of its
//! own ([Pane::frame]), so that only what changed is sent on, and in a tile only the part a drop
//! changed is drawn again over what was there. The water is laid and the shader [SOURCE] worked
//! out here in plain arithmetic ([stamp], [Pane::wet]), the same sums for every pixel as Skia's
//! (tests hold both to Skia's own drawing): Skia, drawing on the processor, ran the shader through
//! an interpreter and paid as much for setting up each drop's picture as for drawing it, which at a
//! 2560-wide window took 30 ms a frame.
//!
//! Its drops are the phone's in its points ([sim::SHORT]), but a point is not the phone's share
//! of the window: it is [POINT] of the window's own pixels, so that a large window has rain of a
//! window's size on it, more drops and not larger ones (the phone's drops, drawn
//! as a share of a computer's window, were blobs).

use std::collections::HashMap;

#[cfg(test)]
use skia_safe::{AlphaType, BlendMode, Color, ColorType, Data, FilterMode, Image, ImageInfo, Matrix, MipmapMode, Paint, Rect, SamplingOptions, color_filters, images};

use super::sim::{self, Drop, Rain};
use crate::backdrop;

/// How many of the window's own (unscaled) pixels one of the rain's points is on a computer: a
/// drop as the phone's is on a phone's screen held at half the distance (the phone's point is
/// two of its pixels, some 0.13 mm, a computer's pixel some 0.25 mm seen twice as far).
pub const POINT: f32 = 1.2;
/// How far the preview's mist is blurred, in its points.
const MIST_BLUR: f32 = 3.5;
/// The largest a drop is in the preview, which the map's blue is a share of.
const RMAX: f32 = 16.;
const SPRITE: usize = 64;
const LEVELS: usize = 16;
/// How many steps of being drawn out as a tear there are pictures of.
const TEARS: usize = 4;
/// How far from its middle a picture of a drop reaches, as a share of its size.
const REACH: f32 = 1.2;
/// How often the drops not running, and the wiped pane, are looked at: ten times a second (the
/// phone's every third frame of thirty).
pub const RESTING_S: f32 = 0.1;
/// How much the wiped pane has to have changed in a tile, nought to one, for it to be drawn again.
const WIPED_STEP: f32 = 0.08;
/// How big a tile is, in the window's pixels: a running drop has a few small tiles drawn again
/// round it, not a sixth of the window (the phone's six columns, which on a 2560-wide window made
/// each tile a drop's 427 pixels square).
pub const TILE: u32 = 96;
/// Where the light the drops glint in comes from (the phone's `light` uniform).
const LIGHT: [f32; 2] = [-0.35, -0.45];
/// The seed the phone's pane rains by (RainSim's default), so that it rains alike.
const SEED: i32 = 9;

/// The pane from the map of its water, as `render` in the preview draws it: the phone's SOURCE
/// as it is. [origin] is where the tile is on the pane, which the street, the mist and the cleared
/// pane are read by. Drawn by [Pane::shade]; Skia runs it only in the test that holds the two
/// alike.
#[cfg_attr(not(test), allow(dead_code))]
const SOURCE: &str = r#"
  uniform shader water;
  uniform shader street;
  uniform shader mist;
  uniform shader clear;
  uniform float unit;
  uniform float2 light;
  uniform float2 origin;

  half4 main(float2 p) {
    float2 at = p + origin;
    half4 w = water.eval(p);
    half4 wiped = clear.eval(at);
    half4 pane = mix(mist.eval(at), street.eval(at), wiped.a);
    float depth = w.a * 2.0;
    if (depth < 0.06) return pane;
    float2 n = (float2(w.r, w.g) * 2.0 - w.a) / w.a;
    float size = w.b / w.a * 16.0 * unit;
    half4 seen = street.eval(at - n * size * 2.6) * 1.22 + 0.04;
    float lean = length(n);
    seen.rgb *= 1.0 - 0.45 * smoothstep(0.75, 0.95, lean);
    float2 off = n - light;
    float glint = exp(-dot(off, off) / 0.03) * clamp((size / unit - 1.5) / 2.0, 0.0, 1.0);
    float foot = smoothstep(0.35, 0.75, n.y) * smoothstep(0.55, 0.8, lean) * (1.0 - smoothstep(0.85, 1.0, lean));
    seen.rgb += 0.75 * glint + 0.18 * foot;
    return mix(pane, half4(seen.rgb, 1.0), smoothstep(0.08, 0.26, depth));
  }
"#;

/// How the picture is cut to the window, as the page cuts it (the window's `Sky`, the logic's
/// `backdrop::Cut`), and how many of the window's pixels its own are ([scale], the window's scale
/// factor), which the drops are sized by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cut {
    pub width: u32,
    pub height: u32,
    pub across: f32,
    pub scale: f32,
}

/// A tile drawn: where it is on the pane and its pixels, RGBA, premultiplied (opaque), read
/// straight into the buffer the window shows, so that no copy of them is made on the way.
pub struct Tile {
    pub index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: slint::SharedPixelBuffer<slint::Rgba8Pixel>,
}

/// A picture read by the shader: its pixels, RGBA as they are (a byte each: the street at half a
/// 2560-wide window is 3.7 MB so, three times that as numbers).
struct Picture {
    width: usize,
    height: usize,
    rgb: Vec<[u8; 4]>,
}

impl Picture {
    fn of(pixels: &[u8], width: usize, height: usize) -> Picture {
        let rgb = pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        Picture { width, height, rgb }
    }

    /// The picture at ([x], [y]) in its own pixels, between its pixels' middles as Skia's linear
    /// filter reads it, its edge pixels going on past it (`TileMode::Clamp`).
    #[inline]
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        self.between(axis(x, self.width), axis(y, self.height))
    }

    /// The picture between the four pixels [across] and [down] name, by their shares.
    #[inline]
    fn between(&self, across: Axis, down: Axis) -> [f32; 3] {
        let (r0, r1) = (down.0 * self.width, down.1 * self.width);
        let (a, b, c, d) = (self.rgb[r0 + across.0], self.rgb[r0 + across.1], self.rgb[r1 + across.0], self.rgb[r1 + across.1]);
        let (fx, fy) = (across.2, down.2);
        let mut out = [0.; 3];
        for i in 0..3 {
            let (a, b, c, d) = (a[i] as f32, b[i] as f32, c[i] as f32, d[i] as f32);
            let top = a + (b - a) * fx;
            let foot = c + (d - c) * fx;
            out[i] = (top + (foot - top) * fy) * (1. / 255.);
        }
        out
    }
}

/// Where a linear filter reads a line of [length] pixels at [at] (in them): the pixel before, the
/// one after, and how far it is from the one to the other; past either end, the end.
type Axis = (usize, usize, f32);

#[inline]
fn axis(at: f32, length: usize) -> Axis {
    let u = at - 0.5;
    let first = u.floor();
    let last = length as i64 - 1;
    let i = first as i64;
    (i.clamp(0, last) as usize, (i + 1).clamp(0, last) as usize, u - first)
}

/// A part of a tile to be drawn again, in the pane's pixels: left, top, right, foot (the last two
/// past it).
type Span = [u32; 4];

/// The rain on a pane as large as the window, and everything it is drawn from.
pub struct Pane {
    cut: Cut,
    pub rain: Rain,
    /// How many of the pane's pixels one of the rain's points is ([POINT] at the window's scale).
    unit: f32,
    /// The street, at half the pane's size, and the mist, at a quarter.
    street: Picture,
    mist: Picture,
    pub columns: usize,
    pub rows: usize,
    /// The tiles a drop has changed in since they were last drawn, and where in each.
    dirty: HashMap<usize, Span>,
    /// Each tile as it was last drawn (the window holds the same pixels): a tile a drop changed
    /// only a part of is that part drawn again over it.
    last: Vec<Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>>,
    /// How each drop looked when it was last drawn, to tell which tiles it has changed in.
    looks: HashMap<u64, [f32; 7]>,
    since_resting: f32,
    /// The wiped pane as the tiles were last drawn with it, a cell a value.
    given: Vec<f32>,
    /// The pictures of a drop, each outline drawn out as a tear so far, as they are made.
    sprites: Vec<Option<Vec<[f32; 4]>>>,
    /// The water of the tile being drawn, a tile's worth, premultiplied RGBA, kept for the next.
    water: Vec<[f32; 4]>,
    /// Which of the pane's pixels were under water when last drawn, a bit each.
    wet_before: Vec<u64>,
    /// How many pixels have been through the shader, for measuring.
    pub shaded: u64,
}

impl Pane {
    /// The rain on a pane cut from [picture] (an encoded picture's bytes), raining a while already;
    /// `None` if the picture cannot be read.
    pub fn new(picture: &[u8], cut: Cut) -> Option<Pane> {
        let (w, h) = (cut.width.max(1), cut.height.max(1));
        let unit = POINT * cut.scale.max(0.1);
        let half = backdrop::Cut { width: (w / 2).max(1), height: (h / 2).max(1), across: cut.across };
        let street_pixels = backdrop::cut(picture, half)?;
        let (mist_pixels, mist_w, mist_h) = misted(street_pixels.as_bytes(), half.width as usize, half.height as usize, MIST_BLUR * unit / 4.);
        let street = Picture::of(street_pixels.as_bytes(), half.width as usize, half.height as usize);
        drop(street_pixels);
        let mist = Picture::of(&mist_pixels, mist_w, mist_h);
        let mut rain = Rain::spread_over(w as f32 / unit, h as f32 / unit, SEED);
        rain.warm();
        let columns = w.div_ceil(TILE) as usize;
        let rows = h.div_ceil(TILE) as usize;
        let given = rain.clear.clone();
        let water = vec![[0.; 4]; (TILE * TILE) as usize];
        let mut pane = Pane {
            cut,
            rain,
            unit,
            street,
            mist,
            columns,
            rows,
            dirty: HashMap::new(),
            last: vec![None; columns * rows],
            looks: HashMap::new(),
            since_resting: 0.,
            given,
            sprites: vec![None; sim::OUTLINES as usize * TEARS],
            water,
            wet_before: vec![0; (w as usize * h as usize).div_ceil(64)],
            shaded: 0,
        };
        pane.all_dirty();
        Some(pane)
    }

    pub fn cut(&self) -> Cut {
        self.cut
    }

    /// Every tile to be drawn again: the first frame, or one asked for whole.
    pub fn all_dirty(&mut self) {
        for index in 0..self.columns * self.rows {
            self.dirty.insert(index, self.whole(index));
        }
    }

    /// The tile at [index], all of it.
    fn whole(&self, index: usize) -> Span {
        let (column, row) = (index % self.columns, index / self.columns);
        let (w, h) = self.tile_size(column, row);
        let (x0, y0) = (column as u32 * TILE, row as u32 * TILE);
        [x0, y0, x0 + w, y0 + h]
    }

    /// [span] of the tile at [index] to be drawn again, with what was to be already.
    fn mark(&mut self, index: usize, span: Span) {
        let whole = self.whole(index);
        let span = [span[0].max(whole[0]), span[1].max(whole[1]), span[2].min(whole[2]), span[3].min(whole[3])];
        if span[0] >= span[2] || span[1] >= span[3] {
            return;
        }
        self.dirty
            .entry(index)
            .and_modify(|was| *was = [was[0].min(span[0]), was[1].min(span[1]), was[2].max(span[2]), was[3].max(span[3])])
            .or_insert(span);
    }

    /// Some rain more, [seconds] of it (at most a tenth of a second at once), and the tiles marked
    /// where a drop has changed how it looks; ten times a second the drops not running and the
    /// wiped pane looked at, where it is misting over again (the phone's `step`).
    pub fn step(&mut self, seconds: f32) {
        let seconds = seconds.min(0.1);
        self.rain.step(seconds);
        let mut next: HashMap<u64, [f32; 7]> = HashMap::with_capacity(self.looks.len() + 8);
        let mut looks = std::mem::take(&mut self.looks);
        self.since_resting += seconds;
        let resting = self.since_resting >= RESTING_S;
        let pixel = 0.35 / self.unit;
        let mut marked: Vec<[f32; 7]> = Vec::new();
        let mut look = |drop: &Drop, looks: &mut HashMap<u64, [f32; 7]>| {
            let now = [drop.x, drop.y, drop.r, drop.shown(), drop.run(), drop.splay(), drop.reach()];
            match looks.remove(&drop.id) {
                Some(was) if !differs(pixel, &was, &now) => {
                    // As it was drawn, so that a drop changing slowly is drawn again once it has
                    // changed enough, not never.
                    next.insert(drop.id, was);
                }
                was => {
                    if let Some(was) = was {
                        marked.push(was);
                    }
                    marked.push(now);
                    next.insert(drop.id, now);
                }
            }
        };
        for drop in &self.rain.sliders {
            look(drop, &mut looks);
        }
        if resting {
            for drop in self.rain.statics.iter().chain(&self.rain.draining) {
                look(drop, &mut looks);
            }
            // Gone: where it was is drawn again without it.
            marked.extend(looks.into_values());
        } else {
            // Not looked at this time: kept as they were drawn, to be looked at next time.
            next.extend(looks);
        }
        self.looks = next;
        for was in &marked {
            self.under(was);
        }
        if resting {
            self.since_resting = 0.;
            self.wiped();
        }
    }

    /// The tiles a drop that looks as [look] has it reaches into, where in them it does.
    fn under(&mut self, look: &[f32; 7]) {
        let (x, y, reach) = (look[0] * self.unit, look[1] * self.unit, look[6] * self.unit);
        let pixels = |at: f32, most: u32| (at.max(0.) as u32).min(most);
        let span = [
            pixels((x - reach).floor(), self.cut.width),
            pixels((y - reach).floor(), self.cut.height),
            pixels((x + reach).ceil() + 1., self.cut.width),
            pixels((y + reach).ceil() + 1., self.cut.height),
        ];
        if span[0] >= span[2] || span[1] >= span[3] {
            return;
        }
        for row in span[1] / TILE..=(span[3] - 1) / TILE {
            for column in span[0] / TILE..=(span[2] - 1) / TILE {
                self.mark(row as usize * self.columns + column as usize, span);
            }
        }
    }

    /// The wiped pane given to the shader afresh where it has changed by enough to be seen since
    /// it was last drawn there: a track just wiped at once, one misting over a step at a time
    /// (the phone's `wiped`).
    fn wiped(&mut self) {
        let cell = self.unit * sim::CELL;
        for row in 0..self.rows {
            for column in 0..self.columns {
                let (c0, r0, c1, r1) = self.cells(column, row, cell);
                let mut change: f32 = 0.;
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        let k = r * self.rain.columns + c;
                        change = change.max((self.rain.clear[k] - self.given[k]).abs());
                    }
                }
                if change < WIPED_STEP {
                    continue;
                }
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        let k = r * self.rain.columns + c;
                        self.given[k] = self.rain.clear[k];
                    }
                }
                let index = row * self.columns + column;
                self.mark(index, self.whole(index));
            }
        }
    }

    /// The cells of the wiped pane under the tile at [column], [row]: first and last across and down.
    fn cells(&self, column: usize, row: usize, cell: f32) -> (usize, usize, usize, usize) {
        let (x0, y0) = ((column as u32 * TILE) as f32, (row as u32 * TILE) as f32);
        let (w, h) = self.tile_size(column, row);
        (
            ((x0 / cell) as usize).min(self.rain.columns - 1),
            ((y0 / cell) as usize).min(self.rain.rows - 1),
            (((x0 + w as f32) / cell) as usize).min(self.rain.columns - 1),
            (((y0 + h as f32) / cell) as usize).min(self.rain.rows - 1),
        )
    }

    fn tile_size(&self, column: usize, row: usize) -> (u32, u32) {
        let (x0, y0) = (column as u32 * TILE, row as u32 * TILE);
        (TILE.min(self.cut.width - x0), TILE.min(self.cut.height - y0))
    }

    /// Whether any tile is waiting to be drawn.
    pub fn changed(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// The tiles a drop has changed in, drawn again: their water, then the pane through the shader.
    pub fn frame(&mut self) -> Vec<Tile> {
        let mut spans: Vec<(usize, Span)> = self.dirty.drain().collect();
        spans.sort_unstable_by_key(|(index, _)| *index);
        // Every drop, once for the frame.
        let drops: Vec<Drop> = self.rain.statics.iter().chain(&self.rain.draining).chain(&self.rain.sliders).cloned().collect();
        spans.into_iter().filter_map(|(index, span)| self.draw(index, span, &drops)).collect()
    }

    /// The tile at [index] with [span] of it drawn again (over it as it was last drawn, or all
    /// of it where it has not been).
    fn draw(&mut self, index: usize, span: Span, drops: &[Drop]) -> Option<Tile> {
        let whole = self.whole(index);
        let [x0, y0, x1, y1] = whole;
        let (w, h) = (x1 - x0, y1 - y0);
        let (mut pixels, span, over) = match self.last[index].take() {
            // The window shares these pixels: the first change to them copies them.
            Some(was) if span != whole => (was, span, true),
            _ => (slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h), whole, false),
        };
        let [sx0, sy0, sx1, sy1] = span;
        self.pour_tile((x0 as f32, y0 as f32), [sx0 as f32, sy0 as f32, sx1 as f32, sy1 as f32], drops);
        let water = std::mem::take(&mut self.water);
        let out = pixels.make_mut_bytes();
        let street_by = self.cut.width as f32 / self.street.width as f32;
        let mist_by = self.cut.width as f32 / self.mist.width as f32;
        let cell = self.unit * sim::CELL;
        let (columns, rows) = (self.rain.columns, self.rain.rows);
        // Where each column and each row of the span reads the mist, the street and the wiped
        // pane: worked out once, not at every pixel.
        let across: Vec<[Axis; 3]> = (sx0..sx1)
            .map(|x| {
                let x = x as f32 + 0.5;
                [axis(x / mist_by, self.mist.width), axis(x / street_by, self.street.width), axis(x / cell, columns)]
            })
            .collect();
        for y in sy0..sy1 {
            let fy = y as f32 + 0.5;
            let down = [axis(fy / mist_by, self.mist.height), axis(fy / street_by, self.street.height), axis(fy / cell, rows)];
            let (j, wrow) = ((y - y0) as usize, (down[2].0 * columns, down[2].1 * columns));
            for (k, x) in (sx0..sx1).enumerate() {
                let i = (x - x0) as usize;
                let wet = bytes_of(water[j * TILE as usize + i]);
                // Dry now and dry when last drawn, drawn over what was there: the pane there is as
                // it was (a change in how it is wiped draws the whole tile again), so it is left.
                let bit = y as usize * self.cut.width as usize + x as usize;
                let now = wet[3] as f32 / 255. * 2. >= 0.06;
                let before = self.wet_before[bit / 64] >> (bit % 64) & 1 == 1;
                if now != before {
                    self.wet_before[bit / 64] ^= 1 << (bit % 64);
                }
                if over && !now && !before {
                    continue;
                }
                self.shaded += 1;
                let a = across[k];
                let mist = self.mist.between(a[0], down[0]);
                let street = self.street.between(a[1], down[1]);
                let g = &self.given;
                let top = g[wrow.0 + a[2].0] + (g[wrow.0 + a[2].1] - g[wrow.0 + a[2].0]) * a[2].2;
                let foot = g[wrow.1 + a[2].0] + (g[wrow.1 + a[2].1] - g[wrow.1 + a[2].0]) * a[2].2;
                let wiped = top + (foot - top) * down[2].2;
                let pane = [0, 1, 2].map(|c| mist[c] + (street[c] - mist[c]) * wiped);
                let colour = self.wet(pane, wet, x as f32 + 0.5, fy);
                let o = (j * w as usize + i) * 4;
                for c in 0..3 {
                    out[o + c] = (colour[c].clamp(0., 1.) * 255. + 0.5) as u8;
                }
                out[o + 3] = 255;
            }
        }
        self.water = water;
        self.last[index] = Some(pixels.clone());
        Some(Tile { index, x: x0, y: y0, width: w, height: h, pixels })
    }

    /// The water on the tile whose corner is at [corner], laid into [Pane::water] from its corner:
    /// the drops reaching into [span] (the pane's pixels), the rest of it left.
    fn pour_tile(&mut self, corner: (f32, f32), span: [f32; 4], drops: &[Drop]) {
        let local = [span[0] - corner.0, span[1] - corner.1, span[2] - corner.0, span[3] - corner.1].map(|v| v.max(0.) as usize);
        // A breath of water over the whole of it, too little to be a drop (the phone's film).
        for row in local[1]..local[3] {
            let at = row * TILE as usize;
            self.water[at + local[0]..at + local[2]].fill([0., 0., 0., 1. / 255.]);
        }
        for drop in drops {
            self.pour(corner, span, local, drop);
        }
    }

    /// One pixel of the pane, at ([x], [y]) on it, with [w] the water there (premultiplied RGBA):
    /// SOURCE's `main`, step by step.
    #[cfg(test)]
    fn shade(&self, w: [u8; 4], x: f32, y: f32) -> [f32; 3] {
        let street_by = self.cut.width as f32 / self.street.width as f32;
        let mist_by = self.cut.width as f32 / self.mist.width as f32;
        let cell = self.unit * sim::CELL;
        let wiped = self.wiped_at(x / cell, y / cell);
        let mist = self.mist.at(x / mist_by, y / mist_by);
        let street = self.street.at(x / street_by, y / street_by);
        let pane = [0, 1, 2].map(|i| mist[i] + (street[i] - mist[i]) * wiped);
        self.wet(pane, w, x, y)
    }

    /// SOURCE's `main` from the pane there ([pane], the mist or the street as wiped): the pane
    /// where there is too little water to be a drop, else the street turned over in the drop.
    #[inline]
    fn wet(&self, pane: [f32; 3], w: [u8; 4], x: f32, y: f32) -> [f32; 3] {
        let a = w[3] as f32 / 255.;
        let depth = a * 2.;
        if depth < 0.06 {
            return pane;
        }
        let street_by = self.cut.width as f32 / self.street.width as f32;
        let (r, g, b) = (w[0] as f32 / 255., w[1] as f32 / 255., w[2] as f32 / 255.);
        let n = [(r * 2. - a) / a, (g * 2. - a) / a];
        let size = b / a * 16. * self.unit;
        let back = self.street.at((x - n[0] * size * 2.6) / street_by, (y - n[1] * size * 2.6) / street_by);
        let lean = n[0].hypot(n[1]);
        let dim = 1. - 0.45 * smoothstep(0.75, 0.95, lean);
        let off = [n[0] - LIGHT[0], n[1] - LIGHT[1]];
        let glint = (-(off[0] * off[0] + off[1] * off[1]) / 0.03).exp() * ((size / self.unit - 1.5) / 2.).clamp(0., 1.);
        let foot = smoothstep(0.35, 0.75, n[1]) * smoothstep(0.55, 0.8, lean) * (1. - smoothstep(0.85, 1., lean));
        let lit = 0.75 * glint + 0.18 * foot;
        let k = smoothstep(0.08, 0.26, depth);
        [0, 1, 2].map(|i| {
            let seen = (back[i] * 1.22 + 0.04) * dim + lit;
            pane[i] + (seen - pane[i]) * k
        })
    }

    /// How clear the pane is wiped at ([u], [v]) in its cells, read between them as the street is.
    #[cfg(test)]
    fn wiped_at(&self, u: f32, v: f32) -> f32 {
        let (columns, rows) = (self.rain.columns, self.rain.rows);
        let (u, v) = (u - 0.5, v - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (xa, xb) = (x0.clamp(0, columns as i64 - 1) as usize, (x0 + 1).clamp(0, columns as i64 - 1) as usize);
        let (ya, yb) = (y0.clamp(0, rows as i64 - 1) as usize, (y0 + 1).clamp(0, rows as i64 - 1) as usize);
        let g = &self.given;
        let top = g[ya * columns + xa] + (g[ya * columns + xb] - g[ya * columns + xa]) * fx;
        let foot = g[yb * columns + xa] + (g[yb * columns + xb] - g[yb * columns + xa]) * fx;
        top + (foot - top) * fy
    }

    /// One drop into a tile's water, as the preview's `blob` adds it: splayed as it lands and
    /// drawing together after, drawn out downward as it runs and narrower above, as a tear, turned
    /// upright by its running, its outline a little uneven, and with the smaller drop run into it
    /// beside it where it has one. As deep as it is there, and the shallower the more it is splayed.
    fn pour(&mut self, (x0, y0): (f32, f32), span: [f32; 4], local: [usize; 4], drop: &Drop) {
        let unit = self.unit;
        let reach = drop.reach() * unit;
        let (x, y) = (drop.x * unit, drop.y * unit);
        if x + reach < span[0] || x - reach > span[2] || y + reach < span[1] || y - reach > span[3] {
            return;
        }
        let Some(look) = Look::of(drop, unit) else { return };
        let index = self.sprite(drop.outline as usize, look.tear);
        let Some(sprite) = self.sprites[index].as_ref() else { return };
        stamp(&mut self.water, local, sprite, &look, x - x0, y - y0, 1.);
        if let Some(twin) = drop.twin.filter(|_| drop.r > 2.) {
            let k = twin[2];
            let (tx, ty) = (x + twin[0] * drop.r * 1.3 * unit - x0, y + twin[1] * drop.r * 1.3 * unit - y0);
            stamp(&mut self.water, local, sprite, &look, tx, ty, k);
        }
    }

    /// A drop of one of the uneven outlines, drawn out as a tear by so much: its depth in alpha
    /// (deepest in the middle, as a lens is), which way its surface faces in red and green (a half
    /// for flat), its blue whole; at half its depth, so that two meeting add up to no more than the
    /// map can hold (the phone's `sprite`, its outline's random numbers Kotlin's).
    fn sprite(&mut self, outline: usize, tear: usize) -> usize {
        let index = outline * TEARS + tear;
        if self.sprites[index].is_none() {
            let pixels = sprite_pixels(outline, tear);
            self.sprites[index] = Some(pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]].map(|v| v as f32 / 255.)).collect());
        }
        index
    }
}

/// The picture of a drop of [outline], drawn out as a tear by [tear] steps: premultiplied RGBA
/// bytes, [SPRITE] square (the phone's `sprite`).
fn sprite_pixels(outline: usize, tear: usize) -> Vec<u8> {
    let mut shape = crate::recap::draw::random::KotlinRandom::new(outline as i32 * 7919 + 1);
    let mut between = |low: f32, high: f32| low + shape.next_float() * (high - low);
    let a1 = between(0.02, 0.07);
    let p1 = between(0., 2. * std::f32::consts::PI);
    let a2 = between(0.01, 0.04);
    let p2 = between(0., 2. * std::f32::consts::PI);
    let run = tear as f32 / (TEARS - 1) as f32;
    let half = SPRITE as f32 / 2.;
    let mut pixels = vec![0u8; SPRITE * SPRITE * 4];
    for j in 0..SPRITE {
        for i in 0..SPRITE {
            let qy = ((j as f32 + 0.5) / half - 1.) * REACH;
            // A tear: narrower above, by how fast it runs.
            let qx = ((i as f32 + 0.5) / half - 1.) * REACH / (1. - 0.55 * run * (-qy).clamp(0., 1.)).max(0.35);
            let angle = qy.atan2(qx);
            let edge = 1. + a1 * (3. * angle + p1).sin() + a2 * (5. * angle + p2).sin();
            let depth = (1. - (qx * qx + qy * qy) / (edge * edge)).max(0.) * 0.5;
            let a = (depth * 255.) as u32;
            let r = (((qx.clamp(-1., 1.) + 1.) / 2. * 255.) as u32).min(255);
            let g = (((qy.clamp(-1., 1.) + 1.) / 2. * 255.) as u32).min(255);
            // Premultiplied by its alpha, as Android's bitmap does what it is given.
            let at = (j * SPRITE + i) * 4;
            pixels[at] = ((r * a + 127) / 255) as u8;
            pixels[at + 1] = ((g * a + 127) / 255) as u8;
            pixels[at + 2] = a as u8;
            pixels[at + 3] = a as u8;
        }
    }
    pixels
}

/// How a drop is laid into the water: its picture, how far stretched each way, turned, how deep
/// and how big a drop it is (the map's blue).
struct Look {
    tear: usize,
    rx: f32,
    ry: f32,
    turn: f32,
    alpha: f32,
    blue: f32,
}

impl Look {
    /// Splayed as it lands and drawing together after, drawn out downward as it runs, turned
    /// upright by its running, and the shallower the more it is splayed; none if it is too little
    /// there to be seen.
    fn of(drop: &Drop, unit: f32) -> Option<Look> {
        let run = drop.run();
        let splay = drop.splay();
        let sx = 1. + 1.6 * splay;
        let sy = 1. + 0.9 * splay;
        let alpha = drop.shown() / (sx * sy).sqrt();
        if alpha <= 0.004 {
            return None;
        }
        let level = (((drop.r / RMAX).clamp(0., 1.) * (LEVELS - 1) as f32) as usize).min(LEVELS - 1);
        Some(Look {
            tear: (run * (TEARS - 1) as f32).round() as usize,
            rx: drop.r * sx * unit,
            ry: drop.r * drop.squash * sy * (1. + 0.45 * run) * unit,
            turn: drop.turn * (1. - run),
            // As a paint's alpha is, in 255ths.
            alpha: ((alpha * 255.) as i32).clamp(0, 255) as f32 / 255.,
            blue: level as f32 / (LEVELS - 1) as f32,
        })
    }
}

/// A drop's picture ([sprite]) added into the tile's [water], [k] times its size ([look]'s),
/// its middle at ([x], [y]) on the tile, in the pixels of [span] (the tile's) alone: as Skia draws
/// it, the picture read between its pixels, its blue scaled, its depth by the look's, added
/// (`Plus`), at most whole.
fn stamp(water: &mut [[f32; 4]], span: [usize; 4], sprite: &[[f32; 4]], look: &Look, x: f32, y: f32, k: f32) {
    let size = SPRITE as f32;
    let (scale_x, scale_y) = (2. * REACH * look.rx * k / size, 2. * REACH * look.ry * k / size);
    if scale_x <= 0. || scale_y <= 0. {
        return;
    }
    let (sin, cos) = look.turn.to_radians().sin_cos();
    let (half_x, half_y) = (REACH * look.rx * k, REACH * look.ry * k);
    let (wide, tall) = (cos.abs() * half_x + sin.abs() * half_y, sin.abs() * half_x + cos.abs() * half_y);
    let from_x = ((x - wide).floor().max(span[0] as f32)) as usize;
    let to_x = ((x + wide).ceil() + 1.).clamp(0., span[2] as f32) as usize;
    let from_y = ((y - tall).floor().max(span[1] as f32)) as usize;
    let to_y = ((y + tall).ceil() + 1.).clamp(0., span[3] as f32) as usize;
    let last = SPRITE as i64 - 1;
    for j in from_y..to_y {
        let qy = j as f32 + 0.5 - y;
        for i in from_x..to_x {
            let qx = i as f32 + 0.5 - x;
            // Back through the turn and the stretch, to the picture's own pixels.
            let u = (qx * cos + qy * sin) / scale_x + size / 2.;
            let v = (-qx * sin + qy * cos) / scale_y + size / 2.;
            if !(0. ..size).contains(&u) || !(0. ..size).contains(&v) {
                continue;
            }
            let (u, v) = (u - 0.5, v - 0.5);
            let (u0, v0) = (u.floor(), v.floor());
            let (fx, fy) = (u - u0, v - v0);
            let (u0, v0) = (u0 as i64, v0 as i64);
            let (ua, ub) = (u0.clamp(0, last) as usize, (u0 + 1).clamp(0, last) as usize);
            let (va, vb) = (v0.clamp(0, last) as usize, (v0 + 1).clamp(0, last) as usize);
            let (p, q, r, t) = (sprite[va * SPRITE + ua], sprite[va * SPRITE + ub], sprite[vb * SPRITE + ua], sprite[vb * SPRITE + ub]);
            let mut seen = [0.; 4];
            for c in 0..4 {
                let top = p[c] + (q[c] - p[c]) * fx;
                let foot = r[c] + (t[c] - r[c]) * fx;
                seen[c] = top + (foot - top) * fy;
            }
            if seen[3] <= 0. {
                continue;
            }
            let into = &mut water[j * TILE as usize + i];
            into[0] = (into[0] + seen[0] * look.alpha).min(1.);
            into[1] = (into[1] + seen[1] * look.alpha).min(1.);
            into[2] = (into[2] + seen[3] * look.blue * look.alpha).min(1.);
            into[3] = (into[3] + seen[3] * look.alpha).min(1.);
        }
    }
}

/// The water at a pixel as the map holds it, in bytes, as the shader reads it.
#[inline]
fn bytes_of(water: [f32; 4]) -> [u8; 4] {
    water.map(|v| (v * 255. + 0.5) as u8)
}

/// Whether a drop looks other than it did when it was last drawn, by as much as can be seen:
/// moved or grown by a third of a pixel ([pixel] in points), or more or less there, drawn out or
/// together by a fiftieth (the phone's `differs`).
fn differs(pixel: f32, was: &[f32; 7], now: &[f32; 7]) -> bool {
    (0..3).any(|i| (was[i] - now[i]).abs() > pixel) || (3..6).any(|i| (was[i] - now[i]).abs() > 0.02)
}

/// GLSL's smoothstep.
#[inline]
fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// The mist: the street ([pixels], RGBA, [w] by [h]) at half its size, blurred as the agreed
/// preview blurs it ([sigma] in its pixels), a little darker, as through glass (the phone's
/// `Mist.blurred`: three boxes each way); with its size.
fn misted(pixels: &[u8], w: usize, h: usize, sigma: f32) -> (Vec<u8>, usize, usize) {
    let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
    // Each pixel the mean of the four under it (Skia's linear filter at exactly half).
    let mut quarter = vec![0u8; hw * hh * 4];
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..4 {
                let at = |xx: usize, yy: usize| pixels[((yy.min(h - 1)) * w + xx.min(w - 1)) * 4 + c] as u32;
                let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                quarter[(y * hw + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    (box_blurred(&quarter, hw, hh, sigma, 0.9), hw, hh)
}

/// [pixels] (RGBA, opaque) blurred by three boxes each way, which is near enough a gaussian's of
/// [sigma], and dimmed by [dim].
fn box_blurred(pixels: &[u8], w: usize, h: usize, sigma: f32, dim: f32) -> Vec<u8> {
    let radius = (((4. * sigma * sigma + 1.).sqrt() - 1.) / 2.).round().max(1.) as i64;
    let mut a: Vec<[u32; 3]> = pixels.chunks_exact(4).map(|p| [p[0] as u32, p[1] as u32, p[2] as u32]).collect();
    let mut b = a.clone();
    let span = (radius * 2 + 1) as u32;
    let pass = |from: &[[u32; 3]], into: &mut [[u32; 3]], rows: bool| {
        let (lines, length) = if rows { (h, w) } else { (w, h) };
        for line in 0..lines {
            let at = |k: i64| {
                let i = k.clamp(0, length as i64 - 1) as usize;
                if rows { from[line * w + i] } else { from[i * w + line] }
            };
            let mut sum = [0u32; 3];
            for k in -radius..=radius {
                let c = at(k);
                for ch in 0..3 {
                    sum[ch] += c[ch];
                }
            }
            for k in 0..length {
                let out = [sum[0] / span, sum[1] / span, sum[2] / span];
                if rows {
                    into[line * w + k] = out;
                } else {
                    into[k * w + line] = out;
                }
                let (add, gone) = (at(k as i64 + radius + 1), at(k as i64 - radius));
                for ch in 0..3 {
                    sum[ch] = sum[ch] + add[ch] - gone[ch];
                }
            }
        }
    };
    for _ in 0..3 {
        pass(&a, &mut b, true);
        pass(&b, &mut a, false);
    }
    a.iter().flat_map(|c| [(c[0] as f32 * dim) as u8, (c[1] as f32 * dim) as u8, (c[2] as f32 * dim) as u8, 255]).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use skia_safe::{RuntimeEffect, TileMode, runtime_effect::ChildPtr};

    use super::*;

    /// The rain's own photograph, or in a build without it (the public source's) another.
    fn picture() -> &'static [u8] {
        backdrop::bytes("rain").or_else(|| backdrop::bytes("grove")).unwrap()
    }

    fn cut(width: u32, height: u32) -> Cut {
        Cut { width, height, across: -1., scale: 1. }
    }

    #[test]
    fn draws_the_whole_pane_at_first_and_only_what_changed_after() {
        let mut pane = Pane::new(picture(), cut(600, 400)).unwrap();
        let first = pane.frame();
        assert_eq!(first.len(), pane.columns * pane.rows, "every tile at first");
        assert!(first.iter().all(|tile| tile.pixels.as_bytes().len() == (tile.width * tile.height * 4) as usize));
        // The first look at the drops resting finds each new, as the phone's does: past it, a
        // second of rain, a frame at a time, never the whole pane again, and something drawn.
        for _ in 0..4 {
            pane.step(sim::STEP_S);
            pane.frame();
        }
        let mut drawn = 0;
        for _ in 0..30 {
            pane.step(sim::STEP_S);
            let tiles = pane.frame();
            assert!(tiles.len() < pane.columns * pane.rows, "the whole pane drawn again for a step");
            drawn += tiles.len();
        }
        assert!(drawn > 0, "nothing drawn in a second of rain");
    }

    #[test]
    fn a_drop_shows_the_street_and_the_rest_is_mist() {
        let mut pane = Pane::new(picture(), cut(540, 540)).unwrap();
        let tiles = pane.frame();
        let lit = tiles.iter().flat_map(|t| t.pixels.as_bytes().chunks_exact(4)).filter(|p| p[3] == 255).count();
        let all: usize = tiles.iter().map(|t| (t.width * t.height) as usize).sum();
        assert_eq!(lit, all, "the pane is opaque");
    }

    #[test]
    fn drops_are_a_windows_size_and_not_the_phones_share_of_it() {
        // The same drops, in points, on a small window and a large one: as many pixels across on
        // both, and on the large one more of them, in proportion to its area.
        let small = Pane::new(picture(), cut(640, 400)).unwrap();
        let large = Pane::new(picture(), cut(2560, 1440)).unwrap();
        assert_eq!(small.unit, large.unit);
        let area = |pane: &Pane| (pane.cut.width * pane.cut.height) as f32;
        assert!((large.rain.spread / small.rain.spread - area(&large) / area(&small)).abs() < 1e-3);
        // At twice the scale, twice the pixels.
        let sharp = Pane::new(picture(), Cut { scale: 2., ..cut(1280, 800) }).unwrap();
        assert_eq!(sharp.unit, 2. * small.unit);
        assert!((sharp.rain.spread - small.rain.spread).abs() < 1e-3);
    }

    /// A tile as Skia draws it through SOURCE itself, from the same water, street, mist and
    /// wiped pane as [Pane::shade] reads.
    fn by_source(pane: &mut Pane, index: usize) -> Vec<u8> {
        let drops: Vec<Drop> = pane.rain.statics.iter().chain(&pane.rain.draining).chain(&pane.rain.sliders).cloned().collect();
        let (column, row) = (index % pane.columns, index / pane.columns);
        let (w, h) = pane.tile_size(column, row);
        let (x0, y0) = (column as u32 * TILE, row as u32 * TILE);
        pane.pour_tile((x0 as f32, y0 as f32), [x0 as f32, y0 as f32, (x0 + w) as f32, (y0 + h) as f32], &drops);
        let water = water_image(&pane.water);
        let image_of = |picture: &Picture| {
            let bytes: Vec<u8> = picture.rgb.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            let info = ImageInfo::new((picture.width as i32, picture.height as i32), ColorType::RGBA8888, AlphaType::Premul, None);
            images::raster_from_data(&info, Data::new_copy(&bytes), picture.width * 4).unwrap()
        };
        let (street, mist) = (image_of(&pane.street), image_of(&pane.mist));
        let clear_bytes: Vec<u8> = pane.given.iter().map(|c| (c * 255.).round().clamp(0., 255.) as u8).collect();
        let clear_info = ImageInfo::new((pane.rain.columns as i32, pane.rain.rows as i32), ColorType::Alpha8, AlphaType::Premul, None);
        let clear = images::raster_from_data(&clear_info, Data::new_copy(&clear_bytes), pane.rain.columns).unwrap();
        let effect = RuntimeEffect::make_for_shader(SOURCE, None).unwrap();
        let linear = SamplingOptions::new(FilterMode::Linear, MipmapMode::None);
        let clamp = (TileMode::Clamp, TileMode::Clamp);
        let scaled = |image: &Image| {
            let by = pane.cut.width as f32 / image.width() as f32;
            image.to_shader(clamp, linear, &Matrix::scale((by, by))).unwrap()
        };
        let cell = pane.unit * sim::CELL;
        let children: Vec<ChildPtr> = vec![
            water.to_shader(clamp, SamplingOptions::default(), None).unwrap().into(),
            scaled(&street).into(),
            scaled(&mist).into(),
            clear.to_shader(clamp, linear, &Matrix::scale((cell, cell))).unwrap().into(),
        ];
        let mut uniforms = vec![0u8; effect.uniform_size()];
        let mut put = |name: &str, values: &[f32]| {
            let uniform = effect.find_uniform(name).unwrap();
            for (i, value) in values.iter().enumerate() {
                let at = uniform.offset() + 4 * i;
                uniforms[at..at + 4].copy_from_slice(&value.to_ne_bytes());
            }
        };
        put("unit", &[pane.unit]);
        put("light", &LIGHT);
        put("origin", &[x0 as f32, y0 as f32]);
        let shader = effect.make_shader(Data::new_copy(&uniforms), &children, None).unwrap();
        let info = ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut out = skia_safe::surfaces::raster(&info, None, None).unwrap();
        let mut paint = Paint::default();
        paint.set_shader(shader);
        out.canvas().draw_rect(Rect::from_wh(w as f32, h as f32), &paint);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        assert!(out.read_pixels(&info, &mut pixels, (w * 4) as usize, (0, 0)));
        pixels
    }

    /// The tile's water as a picture Skia reads.
    fn water_image(water: &[[f32; 4]]) -> Image {
        let bytes: Vec<u8> = water.iter().flat_map(|w| bytes_of(*w)).collect();
        let info = ImageInfo::new((TILE as i32, TILE as i32), ColorType::RGBA8888, AlphaType::Premul, None);
        images::raster_from_data(&info, Data::new_copy(&bytes), TILE as usize * 4).unwrap()
    }

    #[test]
    fn the_water_is_laid_as_skia_lays_it() {
        // Drops of every size, turned, drawn out and splayed, each laid by Skia as the phone lays
        // it (its picture stretched, turned, its blue scaled by a colour matrix, added) and here.
        let unit = 1.7;
        let mut rain = Rain::new(200., 200., 4);
        rain.warm();
        let drops: Vec<Drop> = rain.all().cloned().collect();
        assert!(drops.len() > 20);
        let info = ImageInfo::new((TILE as i32, TILE as i32), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        let mut water = vec![[0.; 4]; (TILE * TILE) as usize];
        let (x0, y0) = (100., 100.);
        for drop in &drops {
            let Some(look) = Look::of(drop, unit) else { continue };
            let pixels = sprite_pixels(drop.outline as usize, look.tear);
            let sprite_info = ImageInfo::new((SPRITE as i32, SPRITE as i32), ColorType::RGBA8888, AlphaType::Premul, None);
            let image = images::raster_from_data(&sprite_info, Data::new_copy(&pixels), SPRITE * 4).unwrap();
            let floats: Vec<[f32; 4]> = pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]].map(|v| v as f32 / 255.)).collect();
            let (x, y) = (drop.x * unit - x0, drop.y * unit - y0);
            stamp(&mut water, [0, 0, TILE as usize, TILE as usize], &floats, &look, x, y, 1.);
            let mut paint = Paint::default();
            paint.set_blend_mode(BlendMode::Plus);
            #[rustfmt::skip]
            let scale = [
                1., 0., 0., 0., 0.,
                0., 1., 0., 0., 0.,
                0., 0., look.blue, 0., 0.,
                0., 0., 0., 1., 0.,
            ];
            paint.set_color_filter(color_filters::matrix_row_major(&scale, None));
            paint.set_alpha((look.alpha * 255.).round() as u8);
            let mut matrix = Matrix::translate((-(SPRITE as f32) / 2., -(SPRITE as f32) / 2.));
            matrix.post_scale((2. * REACH * look.rx / SPRITE as f32, 2. * REACH * look.ry / SPRITE as f32), None);
            matrix.post_rotate(look.turn, None);
            matrix.post_translate((x, y));
            let canvas = surface.canvas();
            canvas.save();
            canvas.concat(&matrix);
            canvas.draw_image_with_sampling_options(&image, (0., 0.), SamplingOptions::new(FilterMode::Linear, MipmapMode::None), Some(&paint));
            canvas.restore();
        }
        let mut skia = vec![0u8; (TILE * TILE * 4) as usize];
        assert!(surface.read_pixels(&info, &mut skia, TILE as usize * 4, (0, 0)));
        let ours: Vec<u8> = water.iter().flat_map(|w| bytes_of(*w)).collect();
        let (mut most, mut sum, mut deep) = (0i32, 0f64, 0usize);
        for (a, b) in ours.iter().zip(&skia) {
            let d = (*a as i32 - *b as i32).abs();
            most = most.max(d);
            sum += d as f64;
        }
        for w in &water {
            if w[3] > 0.1 {
                deep += 1;
            }
        }
        assert!(deep > 500, "only {deep} pixels under water: the test lays no drops");
        let mean = sum / ours.len() as f64;
        assert!(most <= 4 && mean < 0.3, "laid other than Skia lays it: most {most}, mean {mean:.3}");
    }

    #[test]
    fn the_pane_is_drawn_as_the_phones_shader_draws_it() {
        let mut pane = Pane::new(picture(), cut(480, 320)).unwrap();
        pane.frame();
        for _ in 0..20 {
            pane.step(sim::STEP_S);
        }
        let drops: Vec<Drop> = pane.rain.all().cloned().collect();
        let (mut most, mut sum, mut count, mut wet) = (0i32, 0f64, 0usize, 0usize);
        for index in 0..pane.columns * pane.rows {
            let ours = pane.draw(index, pane.whole(index), &drops).unwrap();
            for j in 0..ours.height as usize {
                for i in 0..ours.width as usize {
                    if pane.water[j * TILE as usize + i][3] * 2. >= 0.06 {
                        wet += 1;
                    }
                }
            }
            let skia = by_source(&mut pane, index);
            for (a, b) in ours.pixels.as_bytes().iter().zip(&skia) {
                let d = (*a as i32 - *b as i32).abs();
                most = most.max(d);
                sum += d as f64;
                count += 1;
            }
        }
        assert!(wet > 1000, "only {wet} pixels under water: the test sees no drops");
        let mean = sum / count as f64;
        assert!(most <= 6 && mean < 0.6, "drawn other than SOURCE draws it: most {most}, mean {mean:.2}");
    }

    #[test]
    fn a_tile_drawn_again_in_part_is_as_if_drawn_whole() {
        // Two seconds of rain at sixty frames, each tile drawn again only where a drop changed in
        // it: then each drawn whole afresh. Only what a drop changed too little to be drawn again
        // for (the phone's `differs`) may differ, and that little.
        let mut pane = Pane::new(picture(), cut(480, 320)).unwrap();
        pane.frame();
        for _ in 0..120 {
            pane.step(1. / 60.);
            pane.frame();
        }
        let drops: Vec<Drop> = pane.rain.all().cloned().collect();
        let (mut sum, mut count, mut far) = (0f64, 0usize, 0usize);
        for index in 0..pane.columns * pane.rows {
            let kept = pane.last[index].take().unwrap();
            let fresh = pane.draw(index, pane.whole(index), &drops).unwrap();
            for (a, b) in kept.as_bytes().iter().zip(fresh.pixels.as_bytes()) {
                let d = (*a as i32 - *b as i32).abs();
                sum += d as f64;
                count += 1;
                if d > 24 {
                    far += 1;
                }
            }
        }
        let mean = sum / count as f64;
        assert!(mean < 0.3 && far * 1000 < count, "drawn in parts other than whole: mean {mean:.3}, {far} of {count} far off");
    }

    /// How long a frame of the rain takes to work out and draw here, on the processor, at a
    /// window's size (1600 by 1000, and 2560 by 1440), a frame of the window's at thirty,
    /// sixty and 165 a second: `cargo test --release -p jukebox-logic -- --ignored
    /// rain_frame_cost --nocapture`.
    #[test]
    #[ignore = "measures; run in release"]
    fn rain_frame_cost() {
        {
            let pane = Pane::new(picture(), cut(2560, 1440)).unwrap();
            let at = Instant::now();
            let mut sum = 0.;
            for j in 0..1000 {
                for i in 0..1000 {
                    let wet = if (i + j) % 7 == 0 { [90, 70, 120, 140] } else { [0, 0, 0, 1] };
                    sum += pane.shade(wet, i as f32 + 0.5, j as f32 + 0.5)[0];
                }
            }
            println!("shading a million pixels, a seventh wet: {:.1} ms ({sum:.0})", at.elapsed().as_secs_f64() * 1000.);
        }
        for (width, height) in [(1600, 1000), (2560, 1440)] {
            for rate in [30f32, 60., 165.] {
                let made = Instant::now();
                let mut pane = Pane::new(picture(), cut(width, height)).unwrap();
                let first = pane.frame();
                let made = made.elapsed().as_secs_f64() * 1000.;
                let frames = (rate * 10.) as usize;
                let mut times = Vec::new();
                let mut tiles = 0;
                let shaded = pane.shaded;
                let mut stepping = 0.;
                for _ in 0..frames {
                    let at = Instant::now();
                    pane.step(1. / rate);
                    stepping += at.elapsed().as_secs_f64() * 1000.;
                    let drawn = pane.frame();
                    tiles += drawn.len();
                    times.push(at.elapsed().as_secs_f64() * 1000.);
                }
                times.sort_by(f64::total_cmp);
                let mean = times.iter().sum::<f64>() / times.len() as f64;
                let at = |share: f64| times[((frames - 1) as f64 * share) as usize];
                println!(
                    "{width}x{height} at {rate} fps: made {made:.0} ms ({} tiles); stepping {:.2} ms; a frame mean {mean:.2} ms, median {:.2}, p95 {:.2}, most {:.2}; {:.1} tiles, {:.0} kpx shaded a frame; {:.0}% of a core; drops {} running {}",
                    first.len(),
                    stepping / frames as f64,
                    at(0.5),
                    at(0.95),
                    at(1.),
                    tiles as f64 / frames as f64,
                    (pane.shaded - shaded) as f64 / frames as f64 / 1000.,
                    mean * rate as f64 / 10.,
                    pane.rain.statics.len(),
                    pane.rain.sliders.len(),
                );
            }
        }
    }
}

//! Rain on a window pane (the phone's RainSim.kt), with nothing of drawing in it, so
//! that it can be tested: the drops on the pane, the ones running down it and the ones draining
//! into another, and the pane wiped clear where a drop has run. Everything is measured in points
//! of which the pane's shorter side has [SHORT] (540), as the agreed preview has it; `rain::pane`
//! draws it as large as the window is. Ported line by line, its random numbers Kotlin's
//! (`KotlinRandom`), so that the same seed rains here as on the phone.
//!
//! The rain's rules (which the tests at the foot keep):
//! - Nothing comes or goes at once: a drop lands as a quick swell, one taken up by another drains
//!   into it, and only a very old one dries away, over a few seconds.
//! - A drop runs only once it is heavy enough, gathered from the drops it has touched, rain
//!   landing near drops more often than not; and it runs faster and slower, never a stop and a
//!   start, slowing to a rest as it thins by the beads it leaves.
//! - Its slant is what it started with, and gravity only takes it away: a run grows straighter,
//!   never more crooked. Taking up another makes it the straighter, and a wet track just ahead
//!   of it straightens it onto it.
//! - Two running drops that meet are one, and larger.
//!
//! And the pane: wiped clear where a drop has run, misting over again in a few seconds
//! ([Rain::clear]), and wet there for a good while after ([Rain::wet]), which later drops keep to
//! and rain gathers on.
//!
//! Where Kotlin holds a drop by reference (the one another drains into), a drop here has its
//! own number ([Drop::id]) and the one it drains into is found by it, its last place kept for when
//! it has gone (run off the pane), as the Kotlin object would still be there to be drained to.

use std::collections::HashMap;
use std::f32::consts::PI;

use crate::recap::draw::random::KotlinRandom;

/// The preview's width, which is the screen's shorter side, in its points: every size here is a
/// share of it.
pub const SHORT: f32 = 540.;
/// How many outlines there are to choose from (`rain::pane` draws each).
pub const OUTLINES: i32 = 8;
/// How big a cell of the wiped and wet pane is.
pub const CELL: f32 = 2.;
/// How long a landing drop takes to swell to its size, and an old one to dry away.
pub const LAND_S: f32 = 0.12;
pub const DRY_S: f32 = 3.;
/// As heavy as this, a drop on the pane runs; lighter than [STALL] a running one slows to a rest.
pub const HEAVY: f32 = 9.5;
pub const STALL: f32 = 6.3;
/// About how many drops are running down the pane at once, on the phone's pane.
pub const RUNNING: usize = 6;
/// The phone's pane, 1080 by 2400 pixels, is [SHORT] by this many points: how much rain lands
/// and how many drops run were chosen for a pane that large. A larger pane has rain in proportion
/// ([Rain::spread]).
pub const PHONE_LONG: f32 = 1200.;
/// No drop grows past this, however many it takes up.
pub const BIGGEST: f32 = 15.;
/// How much more rain lands than in the preview: a little (trying it on the phone).
pub const HARDER: f32 = 1.4;
/// How much quicker a drop runs than in the preview: a little.
pub const QUICKER: f32 = 1.25;
/// How fast gravity straightens a run: its slant halves in about this many seconds.
pub const STRAIGHTEN_S: f32 = 2.5;
/// The wet pane dries by half in this long.
pub const WET_HALF_S: f32 = 25.;
/// How the preview stepped, and began: fifty drops, then twelve seconds of rain.
pub const STEP_S: f32 = 1. / 30.;
pub const STARTING: usize = 50;
pub const WARM_S: f32 = 12.;
const TAU: f32 = 2. * PI;

/// The wiped pane mists over as the preview's did, by 1.5% a frame at thirty a second.
fn mist_back_per_s() -> f32 {
    (30.0 * 0.985f64.ln()) as f32
}

fn between(random: &mut KotlinRandom, low: f32, high: f32) -> f32 {
    low + random.next_float() * (high - low)
}

fn normal(random: &mut KotlinRandom) -> f32 {
    let u = random.next_double().max(1e-9);
    ((-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * random.next_double()).cos()) as f32
}

/// Each drop its own: its shape (squashed, turned, uneven, sometimes two run together), its slant,
/// its pace.
#[derive(Clone, Debug)]
pub struct Drop {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub age: f32,
    pub v: f32,
    /// Long: drying away is rare, the pane mostly cleared by the drops that run.
    pub life: f32,
    pub squash: f32,
    pub turn: f32,
    /// A smaller drop run into it: where (a share of its size), how big; or none.
    pub twin: Option<[f32; 3]>,
    pub lean: f32,
    pub pace: f32,
    freqs: [f32; 3],
    phases: [f32; 3],
    /// Which of the uneven outlines it has.
    pub outline: i32,
    /// Where the water it took up is putting it, or nowhere (NaN).
    to_x: f32,
    to_y: f32,
    /// The running drop it is draining into, and where that one was last seen.
    pub into: Option<u64>,
    into_at: (f32, f32),
}

impl Drop {
    fn new(id: u64, x: f32, y: f32, r: f32, age: f32, random: &mut KotlinRandom) -> Drop {
        let life = between(random, 60., 150.);
        let squash = between(random, 0.8, 1.3);
        let turn = between(random, -15., 15.);
        let twin = (random.next_float() < 0.3)
            .then(|| [between(random, -0.6, 0.6), between(random, -0.5, 0.5), between(random, 0.4, 0.75)]);
        let lean = (normal(random) * 0.035).clamp(-0.08, 0.08);
        let pace = between(random, 0.6, 1.3);
        let freqs = [0; 3].map(|_| between(random, 0.15, 0.6));
        let phases = [0; 3].map(|_| between(random, 0., TAU));
        let outline = random.next_below(OUTLINES);
        Drop {
            id,
            x,
            y,
            r,
            age,
            v: 0.,
            life,
            squash,
            turn,
            twin,
            lean,
            pace,
            freqs,
            phases,
            outline,
            to_x: f32::NAN,
            to_y: f32::NAN,
            into: None,
            into_at: (x, y),
        }
    }

    /// How much of it is there: swelling in as it lands, drying away when old.
    pub fn shown(&self) -> f32 {
        let landing = 1. - (1. - (self.age / LAND_S).min(1.)).powi(3);
        let going = if self.into.is_some() { 1. } else { ((self.life + DRY_S - self.age) / DRY_S).clamp(0., 1.) };
        landing * going
    }

    /// How far it has drawn out downward with running, nought to one.
    pub fn run(&self) -> f32 {
        (self.v / 70.).min(1.)
    }

    /// How far it is still splayed from landing, nought once drawn together.
    pub fn splay(&self) -> f32 {
        (-self.age / 0.07).exp()
    }

    /// How far from its middle it reaches, drawn out, splayed and with its twin.
    pub fn reach(&self) -> f32 {
        self.r * (1.3 * (1. + 1.6 * self.splay()) * (1. + 0.45 * self.run()) * self.squash + 1.2) + 2.
    }
}

/// The rain on a pane [w] by [h] points.
pub struct Rain {
    pub w: f32,
    pub h: f32,
    pub statics: Vec<Drop>,
    pub sliders: Vec<Drop>,
    pub draining: Vec<Drop>,
    random: KotlinRandom,
    next_id: u64,
    /// How long it has rained, for the gusts and each running drop's pace.
    pub time: f32,
    /// The pane in cells of [CELL] points: how clear it is wiped, and how wet.
    pub columns: usize,
    pub rows: usize,
    pub clear: Vec<f32>,
    pub wet: Vec<f32>,
    /// How many of the phone's panes this one is, by its area: the rain landing on it, the drops
    /// there at first and the drops running on it are so many times the phone's (one for the
    /// phone's, as RainSim has it; a computer's window draws its drops smaller than the phone
    /// does, so its pane is larger in points, `rain::pane::POINT`).
    pub spread: f32,
    /// The time since the pane last misted over and dried a little: it does so at most as often
    /// as the phone steps, thirty times a second, the whole pane at once.
    fading: f32,
    /// Each drop looked at against every other, as RainSim does, not by squares: for the test
    /// that holds the two to the same rain.
    #[cfg(test)]
    every_with_every: bool,
}

impl Rain {
    pub fn new(w: f32, h: f32, seed: i32) -> Rain {
        let columns = (w / CELL) as usize + 1;
        let rows = (h / CELL) as usize + 1;
        Rain {
            w,
            h,
            statics: Vec::new(),
            sliders: Vec::new(),
            draining: Vec::new(),
            random: KotlinRandom::new(seed),
            next_id: 0,
            time: 0.,
            columns,
            rows,
            clear: vec![0.; columns * rows],
            wet: vec![0.; columns * rows],
            spread: 1.,
            fading: 0.,
            #[cfg(test)]
            every_with_every: false,
        }
    }

    /// The rain on a pane [w] by [h] points, as much of it as on the phone's for its area.
    pub fn spread_over(w: f32, h: f32, seed: i32) -> Rain {
        let mut rain = Rain::new(w, h, seed);
        rain.spread = w * h / (SHORT * PHONE_LONG);
        rain
    }

    /// Raining a while first, unseen, so that the pane is as it would be after raining a while.
    pub fn warm(&mut self) {
        for _ in 0..(STARTING as f32 * self.spread).round() as usize {
            let age = between(&mut self.random, 0., 20.);
            self.land(age);
        }
        for _ in 0..(WARM_S / STEP_S) as usize {
            self.step(STEP_S);
        }
    }

    /// Some rain more, [dt] seconds of it.
    pub fn step(&mut self, dt: f32) {
        self.time += dt;
        // In gusts: the rain comes harder and softer.
        let gust = 1. + 0.9 * (self.time * 1.3).sin() + 0.5 * (self.time * 3.7 + 1.).sin();
        let landing = self.poisson((1.8 * gust).max(0.45) * HARDER * self.spread * dt);
        for _ in 0..landing {
            self.land(0.);
        }
        for drop in self.statics.iter_mut().chain(&mut self.sliders).chain(&mut self.draining) {
            drop.age += dt;
        }
        self.statics.retain(|drop| drop.age < drop.life + DRY_S);
        self.gather(dt);
        self.slide(dt);
        self.meet();
        self.drain(dt);
        self.fading += dt;
        if self.fading >= STEP_S * 0.999 {
            self.fade(self.fading);
            self.fading = 0.;
        }
    }

    fn new_drop(&mut self, x: f32, y: f32, r: f32, age: f32) -> Drop {
        self.next_id += 1;
        Drop::new(self.next_id, x, y, r, age, &mut self.random)
    }

    fn land(&mut self, age: f32) {
        // Mostly small drops, now and then a big one; none so small it is only a glint, none huge.
        let r = (1.75 + 0.3 * normal(&mut self.random)).exp().clamp(3.6, 10.);
        let mut x = between(&mut self.random, 0., self.w);
        let mut y = between(&mut self.random, 0., self.h);
        // Fewer running than there should be: more of the rain falls where drops already are.
        let near = 0.25 + 0.35 * (1. - self.sliders.len() as f32 / (RUNNING as f32 * self.spread)).max(0.);
        if !self.statics.is_empty() && age == 0. && self.random.next_float() < near {
            let at = self.heavy_pick();
            let (ax, ay, ar) = (self.statics[at].x, self.statics[at].y, self.statics[at].r);
            let angle = between(&mut self.random, 0., TAU);
            let reach = (ar + r) * between(&mut self.random, 0.5, 0.9);
            x = ax + angle.cos() * reach;
            y = ay + angle.sin() * reach;
        }
        let drop = self.new_drop(x, y, r, age);
        self.statics.push(drop);
    }

    /// A drop on the pane, the larger and the wetter where it is the likelier: its place.
    fn heavy_pick(&mut self) -> usize {
        let total: f32 = self.statics.iter().map(|drop| self.weight(drop)).sum();
        let mut left = self.random.next_float() * total;
        for (at, drop) in self.statics.iter().enumerate() {
            left -= self.weight(drop);
            if left <= 0. {
                return at;
            }
        }
        self.statics.len() - 1
    }

    fn weight(&self, drop: &Drop) -> f32 {
        drop.r * drop.r * (1. + 3. * self.wet_at(drop.x, drop.y))
    }

    /// Drops that touch on the pane are one: the smaller drains into the larger, which eases a
    /// little toward it; heavy enough, it runs.
    fn gather(&mut self, dt: f32) {
        let mut order: Vec<usize> = (0..self.statics.len()).collect();
        // Kotlin's sortedByDescending: stable, the larger first.
        order.sort_by(|&a, &b| self.statics[b].r.partial_cmp(&self.statics[a].r).unwrap_or(std::cmp::Ordering::Equal));
        let mut taken = vec![false; self.statics.len()];
        let mut drained: Vec<usize> = Vec::new();
        // The drops by where they are, in squares as wide as the farthest two can be and touch, so
        // that each looks only at those near it (a computer's window has hundreds more than the
        // phone's pane, each against every other was most of a step): in the same order as
        // RainSim looks at them all, so that it comes to the same.
        let reach = 2. * BIGGEST * 0.85;
        let square = |x: f32, y: f32| ((x / reach).floor() as i32, (y / reach).floor() as i32);
        let mut rank = vec![0; self.statics.len()];
        let mut squares: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (at, &d) in order.iter().enumerate() {
            rank[d] = at;
            squares.entry(square(self.statics[d].x, self.statics[d].y)).or_default().push(d);
        }
        let mut near: Vec<usize> = Vec::new();
        for &d in &order {
            if taken[d] {
                continue;
            }
            let (sx, sy) = square(self.statics[d].x, self.statics[d].y);
            near.clear();
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(found) = squares.get(&(sx + dx, sy + dy)) {
                        near.extend(found);
                    }
                }
            }
            near.sort_unstable_by_key(|&e| rank[e]);
            #[cfg(test)]
            if self.every_with_every {
                near.clear();
                near.extend(order.iter().copied());
            }
            for &e in &near {
                if e == d || taken[e] {
                    continue;
                }
                let (dd, ee) = (&self.statics[d], &self.statics[e]);
                if ee.r > dd.r || ee.age < LAND_S {
                    continue;
                }
                if (ee.x - dd.x).hypot(ee.y - dd.y) < (dd.r + ee.r) * 0.85 {
                    let (ex, ey, er) = (ee.x, ee.y, ee.r);
                    let drop = &mut self.statics[d];
                    let share = er * er / (drop.r * drop.r + er * er);
                    drop.to_x = drop.x + (ex - drop.x) * share;
                    drop.to_y = drop.y + (ey - drop.y) * share;
                    drop.r = BIGGEST.min((drop.r * drop.r + er * er).sqrt());
                    drop.life = drop.life.max(drop.age + 60.);
                    let (id, at) = (drop.id, (drop.x, drop.y));
                    let other = &mut self.statics[e];
                    other.into = Some(id);
                    other.into_at = at;
                    taken[e] = true;
                    drained.push(e);
                }
            }
        }
        // Taken up, a drop drains into the one that took it, in the order they were taken.
        for &e in &drained {
            let drop = self.statics[e].clone();
            self.draining.push(drop);
        }
        let mut at = 0;
        self.statics.retain(|_| {
            at += 1;
            !taken[at - 1]
        });
        let ease = 1. - 0.75f64.powf(f64::from(dt / STEP_S)) as f32;
        let mut kept = Vec::with_capacity(self.statics.len());
        for mut d in std::mem::take(&mut self.statics) {
            // Eased to where the water it took up has put it, never moved at once.
            if !d.to_x.is_nan() {
                d.x += (d.to_x - d.x) * ease;
                d.y += (d.to_y - d.y) * ease;
                if (d.to_x - d.x).abs() < 0.1 && (d.to_y - d.y).abs() < 0.1 {
                    d.to_x = f32::NAN;
                    d.to_y = f32::NAN;
                }
            }
            // Heavy enough, it runs: from rest, easing into it.
            if d.r >= HEAVY {
                d.to_x = f32::NAN;
                d.to_y = f32::NAN;
                self.sliders.push(d);
            } else {
                kept.push(d);
            }
        }
        self.statics = kept;
    }

    fn slide(&mut self, dt: f32) {
        let straighten = (-dt * 2f32.ln() / STRAIGHTEN_S).exp();
        let mut beads: Vec<Drop> = Vec::new();
        let mut i = 0;
        while i < self.sliders.len() {
            let mut d = self.sliders[i].clone();
            // Its pace wanders smoothly, slower and faster: a slow mix of a few waves of its own.
            let mut waves = 0.;
            for k in 0..3 {
                waves += (self.time * d.freqs[k] * TAU + d.phases[k]).sin();
            }
            let swell = 0.5 + 0.5 * waves / 3.;
            // Heavier is faster; one grown too light to run, by the beads it leaves, comes to rest.
            let target = if d.r > STALL { (16. + 6.5 * d.r) * d.pace * (0.35 + 0.8 * swell) * QUICKER } else { 0. };
            // With weight to it: it eases toward that pace, and never jumps to it.
            d.v += (target - d.v) * (dt * 2.2).min(1.);
            // Gravity straightens it: its slant only ever grows less.
            d.lean *= straighten;
            self.keep_to_wet(&mut d);
            let (x0, y0) = (d.x, d.y);
            d.y += d.v * dt;
            d.x += d.v * dt * d.lean;
            self.track(x0, y0 - d.r, d.x, d.y - d.r, (d.r * 1.1).max(2.));
            // Takes up what it meets: they drain into it.
            let mut s = 0;
            while s < self.statics.len() {
                let other = &self.statics[s];
                if (other.x - d.x).abs() < d.r + other.r && (other.y - d.y).abs() < d.r + other.r {
                    let mut met = self.statics.remove(s);
                    met.into = Some(d.id);
                    met.into_at = (d.x, d.y);
                    d.r = BIGGEST.min((d.r * d.r + met.r * met.r).sqrt());
                    // Taking up another, it is heavier and gives way a little faster.
                    d.v += 3. * met.r;
                    self.draining.push(met);
                } else {
                    s += 1;
                }
            }
            // Leaves a few beads behind, now and then, the more the faster it goes.
            if self.random.next_float() < 0.036 * d.v * dt {
                let bx = d.x + between(&mut self.random, -d.r * 0.4, d.r * 0.4);
                let by = d.y - d.r * between(&mut self.random, 1.5, 3.);
                let br = between(&mut self.random, 2., 3.4);
                let mut bead = self.new_drop(bx, by, br, 0.);
                bead.life = between(&mut self.random, 20., 45.);
                beads.push(bead);
                d.r -= 0.12;
            }
            if d.r <= STALL && d.v < 1.5 {
                // Come to rest, a drop on the pane like any other, until another runs into it.
                self.sliders.remove(i);
                d.v = 0.;
                self.statics.push(d);
            } else if d.y - d.r * 2. > self.h {
                self.sliders.remove(i);
            } else {
                self.sliders[i] = d;
                i += 1;
            }
        }
        self.statics.extend(beads);
    }

    /// A wet track just below and beside it: it keeps to it, as water runs where water ran.
    /// Straightened onto it, never turned off its way, and drawn sideways only a little.
    fn keep_to_wet(&self, d: &mut Drop) {
        if d.v <= 5. {
            return;
        }
        let ahead = d.y + d.r * 1.5;
        let (mut best, mut best_x) = (0., 0.);
        let mut x = d.x - d.r;
        while x <= d.x + d.r {
            let here = self.wet_at(x, ahead);
            if here > best {
                best = here;
                best_x = x;
            }
            x += CELL;
        }
        if best > 0.3 {
            d.lean = 0.;
            d.x += ((best_x - d.x) * 0.15).clamp(-0.4, 0.4);
        }
    }

    /// Two running drops that meet are one: the smaller drains into the larger, which is the
    /// heavier and the straighter for it.
    fn meet(&mut self) {
        let mut i = 0;
        'outer: while i < self.sliders.len() {
            let mut j = i + 1;
            while j < self.sliders.len() {
                let (a, b) = (&self.sliders[i], &self.sliders[j]);
                if (a.x - b.x).abs() < (a.r + b.r) * 0.8 && (a.y - b.y).abs() < (a.r + b.r) * 0.9 {
                    let (big, small) = if a.r >= b.r { (i, j) } else { (j, i) };
                    let (sr, sv) = (self.sliders[small].r, self.sliders[small].v);
                    let target = &mut self.sliders[big];
                    let share = target.r * target.r / (target.r * target.r + sr * sr);
                    target.r = BIGGEST.min((target.r * target.r + sr * sr).sqrt());
                    target.v = target.v.max(sv) + 2. * sr;
                    // Its slant only ever less, as gravity has it: the heavier water goes straighter.
                    target.lean *= share;
                    let (id, at) = (target.id, (target.x, target.y));
                    let mut gone = self.sliders.remove(small);
                    gone.into = Some(id);
                    gone.into_at = at;
                    self.draining.push(gone);
                    // Gone from where it was in the list, the next one is there now: looked at in its place.
                    if small == i {
                        continue 'outer;
                    }
                    continue;
                }
                j += 1;
            }
            i += 1;
        }
    }

    /// Drawn into the drop that met it, and smaller as it goes.
    fn drain(&mut self, dt: f32) {
        let k = (dt / 0.12).min(1.);
        let places: Vec<(u64, f32, f32)> = self
            .statics
            .iter()
            .chain(&self.sliders)
            .chain(&self.draining)
            .map(|drop| (drop.id, drop.x, drop.y))
            .collect();
        self.draining.retain_mut(|s| {
            let Some(into) = s.into else { return false };
            if let Some(&(_, x, y)) = places.iter().find(|(id, ..)| *id == into) {
                s.into_at = (x, y);
            }
            s.x += (s.into_at.0 - s.x) * k;
            s.y += (s.into_at.1 - s.y) * k;
            s.r *= 1. - k * 0.8;
            s.r >= 0.3
        });
    }

    /// The pane mists over again where it was wiped, in a few seconds, and dries where it was
    /// wet, in half a minute.
    fn fade(&mut self, dt: f32) {
        let mist = (dt * mist_back_per_s()).exp();
        let dry = (-dt * 2f32.ln() / WET_HALF_S).exp();
        for clear in &mut self.clear {
            if *clear > 0. {
                *clear = if *clear < 0.004 { 0. } else { *clear * mist };
            }
        }
        for wet in &mut self.wet {
            if *wet > 0. {
                *wet = if *wet < 0.004 { 0. } else { *wet * dry };
            }
        }
    }

    /// Where a drop ran, from ([x0], [y0]) to ([x1], [y1]), [width] wide: wiped clear, and wet.
    fn track(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32) {
        let half = width / 2.;
        let c0 = (((x0.min(x1) - half) / CELL) as i64).max(0);
        let c1 = (((x0.max(x1) + half) / CELL) as i64).min(self.columns as i64 - 1);
        let r0 = (((y0.min(y1) - half) / CELL) as i64).max(0);
        let r1 = (((y0.max(y1) + half) / CELL) as i64).min(self.rows as i64 - 1);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length = dx * dx + dy * dy;
        for row in r0..=r1 {
            for column in c0..=c1 {
                let px = (column as f32 + 0.5) * CELL;
                let py = (row as f32 + 0.5) * CELL;
                let along = if length > 0. { (((px - x0) * dx + (py - y0) * dy) / length).clamp(0., 1.) } else { 0. };
                let far = (px - (x0 + dx * along)).hypot(py - (y0 + dy * along));
                // Soft at its sides, as the preview's wiped track is blurred a little.
                let how = ((half + 1.5 - far) / 3.).clamp(0., 1.);
                if how <= 0. {
                    continue;
                }
                let k = row as usize * self.columns + column as usize;
                self.clear[k] = self.clear[k].max(how);
                self.wet[k] = self.wet[k].max(how);
            }
        }
    }

    pub fn wet_at(&self, x: f32, y: f32) -> f32 {
        // As Kotlin's toInt: towards nought, so a little left of the pane is its first column.
        let (column, row) = ((x / CELL) as i64, (y / CELL) as i64);
        if column < 0 || row < 0 || column >= self.columns as i64 || row >= self.rows as i64 {
            return 0.;
        }
        self.wet[row as usize * self.columns + column as usize]
    }

    fn poisson(&mut self, mean: f32) -> usize {
        // Few enough a step that counting arrivals one by one is plenty.
        let limit = (-mean).exp();
        let mut count = 0;
        let mut product = self.random.next_float();
        while product > limit {
            count += 1;
            product *= self.random.next_float();
        }
        count
    }

    /// Every drop there is, on the pane, running and draining.
    pub fn all(&self) -> impl Iterator<Item = &Drop> {
        self.statics.iter().chain(&self.draining).chain(&self.sliders)
    }
}

#[cfg(test)]
mod tests {
    //! The rules for the rain on Rainy glass, as the phone's RainSimTest keeps them: a
    //! few minutes of rain on an upright pane, looked at after every step.
    use std::collections::HashMap;

    use super::*;

    fn rain(seed: i32) -> Rain {
        let mut rain = Rain::new(SHORT, SHORT * 2.2, seed);
        rain.warm();
        rain
    }

    #[test]
    fn a_running_drop_only_ever_grows_straighter() {
        for seed in 1..=3 {
            let mut sim = rain(seed);
            let mut leans: HashMap<u64, f32> = HashMap::new();
            for _ in 0..3_000 {
                sim.step(STEP_S);
                for drop in &sim.sliders {
                    // Never more crooked than it was: gravity only takes its slant away.
                    if let Some(&was) = leans.get(&drop.id) {
                        assert!(drop.lean.abs() <= was.abs() + 1e-6, "slant grew from {was} to {}", drop.lean);
                    }
                    leans.insert(drop.id, drop.lean);
                }
            }
        }
    }

    #[test]
    fn nothing_comes_or_goes_at_once() {
        let mut sim = rain(9);
        // The pane as it is after raining a while: these were there already.
        let mut before: HashMap<u64, [f32; 3]> = sim.all().map(|d| (d.id, [d.shown(), d.r, d.y])).collect();
        for _ in 0..3_000 {
            sim.step(STEP_S);
            let mut now = HashMap::new();
            for drop in sim.all() {
                // A drop new on the pane is still swelling in.
                if !before.contains_key(&drop.id) && drop.into.is_none() {
                    assert!(drop.shown() < 1., "came in whole");
                }
                now.insert(drop.id, [drop.shown(), drop.r, drop.y]);
            }
            for (id, was) in &before {
                if now.contains_key(id) {
                    continue;
                }
                // Gone: dried away to nothing, drained away to nothing, or run off the foot of the pane.
                let (dried, drained, ran_off) = (was[0] <= 0.05, was[1] < 0.6, was[2] > sim.h);
                assert!(dried || drained || ran_off, "went at once: shown {}, size {}, at {}", was[0], was[1], was[2]);
            }
            before = now;
        }
    }

    #[test]
    fn only_a_heavy_drop_runs() {
        let mut sim = rain(9);
        let mut resting: HashMap<u64, f32> = HashMap::new();
        for _ in 0..3_000 {
            sim.step(STEP_S);
            for drop in &sim.sliders {
                let Some(&was) = resting.get(&drop.id) else { continue };
                // It came to run from rest: it was heavy enough, or became so taking up another.
                assert!(drop.r >= HEAVY - 0.13 || was >= HEAVY, "ran at {was}");
            }
            resting = sim.statics.iter().map(|d| (d.id, d.r)).collect();
        }
    }

    #[test]
    fn no_drop_grows_past_the_largest_and_the_pane_never_fills_up() {
        let mut sim = rain(9);
        let mut most = 0;
        for _ in 0..9_000 {
            sim.step(STEP_S);
            for drop in sim.all() {
                assert!(drop.r <= BIGGEST + 1e-4, "grew to {}", drop.r);
            }
            most = most.max(sim.statics.len());
        }
        // Five minutes of rain: drops keep coming, and running ones and drying keep the pane from filling.
        assert!(most < 400, "as many as {most} on the pane at once");
    }

    #[test]
    fn drops_run_now_and_then() {
        let mut sim = rain(9);
        let mut seen = 0;
        for _ in 0..1_800 {
            sim.step(STEP_S);
            if !sim.sliders.is_empty() {
                seen += 1;
            }
        }
        // Over a minute, drops are running much of the time: the rain is seen to move.
        assert!(seen > 600, "running in only {seen} steps of 1800");
    }
    /// Where every drop is, summed, and how many there are.
    fn fingerprint(sim: &Rain) -> (usize, f64) {
        let sum = sim.all().map(|d| (d.x as f64) * 3. + (d.y as f64) * 7. + d.r as f64 + d.id as f64).sum();
        (sim.all().count(), sum)
    }

    #[test]
    fn drops_looked_at_by_their_squares_rain_as_rainsim_does() {
        // RainSim looks at each drop on the pane against every other; here, at those in the squares
        // round it. A minute of the phone's rain, and some on a pane four times as wide, come to
        // the same either way.
        for (w, steps) in [(SHORT, 1_800), (SHORT * 4., 600)] {
            let mut ways = [false, true].map(|every| {
                let mut sim = Rain::spread_over(w, SHORT * 2.2, 9);
                sim.every_with_every = every;
                sim.warm();
                sim
            });
            for _ in 0..steps {
                for sim in &mut ways {
                    sim.step(STEP_S);
                }
            }
            assert_eq!(fingerprint(&ways[0]), fingerprint(&ways[1]), "{w} wide");
            // And a wider pane does not fill up: rain in proportion to its area, as much on it.
            assert!(ways[0].statics.len() < (400. * ways[0].spread) as usize);
        }
    }
}

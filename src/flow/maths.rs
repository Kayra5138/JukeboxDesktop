//! The rack's arithmetic, the phone's CoverFlow.tsx whole: where each record stands, how far it
//! is turned and how large it is for how far it is from the front (the fan), how big a sleeve is
//! for the room the rack has, and how the rack moves under a finger and glides to rest after it.
//! What a sleeve looks like turned is worked out here too: the phone's Android draws a view
//! turned about its middle through a camera at the perspective's distance (RN's rotateY with
//! perspective, made a View's rotationY and camera distance), then moved across by the fan.

/// How many cards either side of the front one the phone draws near (NEIGHBOURS): as many as its
/// frame shows. The window draws as many as it shows, to the fan's end ([in_sight]).
pub const NEIGHBOURS: usize = 9;
/// How far either side the fan goes, the last faded to nothing behind the one before it
/// (FAR_NEIGHBOURS).
pub const FAR_NEIGHBOURS: usize = 18;
/// How far off the rack can be seen from, as the share of its size it is then drawn at.
pub const FAR_MOST: f32 = 0.42;
/// Seen from further than this, the phone puts up the records past [NEIGHBOURS] (FAR_WIDE).
#[cfg(any(test, feature = "testing"))]
pub const FAR_WIDE: f32 = 0.85;
/// How many more pictures are made ready past the last that shows, either side (AHEAD).
pub const AHEAD: usize = 6;
/// Seen from far off, how many either side of the front the phone draws from their pictures
/// once the rack is still, the rest from its small copies (SHARP). The window makes every
/// record in sight from its picture, at the size it is seen at ([picture_size]).
#[cfg(any(test, feature = "testing"))]
pub const SHARP: usize = 1;

/// Where each record sits, as a share of a sleeve's width from the middle, one entry per step
/// back through the rack (SPREAD): out to nearly clear at the first step, then closing up, so
/// that they overlap and each shows a slice of itself past the one in front.
pub const SPREAD: [f32; 19] = [0., 0.6, 0.75, 0.88, 0.99, 1.08, 1.16, 1.23, 1.29, 1.35, 1.41, 1.47, 1.53, 1.59, 1.65, 1.71, 1.77, 1.82, 1.82];
/// On its way between the front and the first step, how far out a sleeve is at a quarter, a half
/// and three quarters of the way: out quickly, so that the one leaving and the one coming are
/// apart as they pass (LEAVING).
pub const LEAVING: [(f32, f32); 3] = [(0.25, 0.28), (0.5, 0.45), (0.75, 0.55)];
/// How much of its size a record has left at each step back (SCALE).
pub const SCALE: [f32; 19] = [1., 0.9, 0.86, 0.83, 0.8, 0.78, 0.76, 0.74, 0.72, 0.7, 0.68, 0.66, 0.64, 0.62, 0.6, 0.58, 0.56, 0.54, 0.54];
/// How far a record is turned once it is off the front, in degrees (ANGLE).
pub const ANGLE: f32 = 72.;
/// How soon the turning curve leaves its square for its slow approach (TURN_SOFT).
const TURN_SOFT: f32 = 0.35;
/// The curve as the animation is given it: this many points a step (TURN_POINTS).
const TURN_POINTS: usize = 4;
/// How far a finger goes for one record, as a share of a sleeve's width (RAIL_STEP).
pub const RAIL_STEP: f32 = 0.9;
/// How long a glide to rest takes at the most, in milliseconds; from standing, the least and how
/// much more each point of the way (GLIDE_LONGEST, GLIDE_LEAST, GLIDE_PER_POINT).
const GLIDE_LONGEST: f32 = 1400.;
const GLIDE_LEAST: f32 = 220.;
const GLIDE_PER_POINT: f32 = 1.3;
/// Back to the start: from how many records off it slides the rest of the way, and in how long.
pub const BACK_FROM: f32 = 8.;
pub const BACK_MS: f32 = 380.;
/// How many times over the same share of its speed a glide loses across its length (SLOWING).
const SLOWING: f32 = 4.5;
/// How far past either end the rack goes for a finger, as a share of how far the finger goes.
const PAST_END: f32 = 0.35;
/// Slower than this when let go of, in points a millisecond, the finger had stopped.
const STILL_SPEED: f32 = 0.15;
/// How far a throw carries, in milliseconds of the speed it was let go at (THROW_REACH).
const THROW_REACH: f32 = 160.;
/// How much of its size a record passing the front keeps at its fastest, and how fast that is,
/// in points a millisecond (RECEDED, RECEDE_SPEED).
const RECEDED: f32 = 0.86;
const RECEDE_SPEED: f32 = 3.;
/// Depth of the perspective, in the phone's points (PERSPECTIVE).
pub const PERSPECTIVE: f32 = 900.;
/// Room the name of what is in front takes off the floor (CAPTION_LIFT; the window's is
/// Sizes.rack-caption-lift).
#[cfg(any(test, feature = "testing"))]
pub const CAPTION_LIFT: f32 = 18.;
/// The margin the rack keeps from the edges of whatever it is given (EDGE).
const EDGE: f32 = 10.;
/// How far off a record the rack can be and still be square on it, in records.
pub const SQUARE_ENOUGH: f32 = 0.01;
/// Which sleeve the rack is sized to hold, counting out from the front (FITS_TO).
const FITS_TO: usize = 3;
/// How much of a sleeve its reflection takes up on the shelf below it (MIRROR).
pub const MIRROR: f32 = 0.38;
/// How much of the picture the reflection shows at its top, fading to none at its foot.
pub const MIRROR_FROM: f32 = 0.45;

/// The room the caption takes for the size of writing (captionHeight): some thirty-three points
/// of it the two lines. Drawn over the reflection, it takes no room from the rack; the window
/// lays its two lines out itself.
#[cfg(any(test, feature = "testing"))]
pub fn caption_height(font_scale: f32) -> f32 {
    js_round(19. + 33. * font_scale.clamp(1., 2.))
}

/// JavaScript's Math.round: halves up.
pub fn js_round(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// How far a sleeve is turned, in degrees, [away] steps from the front (turnOf): as the square of
/// how far it has come at first, then ever more slowly toward [ANGLE].
pub fn turn_of(away: f32) -> f32 {
    let square = away * away;
    ANGLE * (square / (square + TURN_SOFT))
}

/// How far out a sleeve is [away] from the front, at a step or on the way off it (spreadAt).
fn spread_at(away: f32) -> f32 {
    LEAVING.iter().find(|(at, _)| *at == away).map_or_else(|| SPREAD[away as usize], |(_, out)| *out)
}

/// The tables the cards are placed from, as the phone's thread that draws is handed them: where
/// the fan is given (every step and the way off the front, both ways), how far out at each, how
/// far turned along the curve's points, and how large at each step.
pub struct Tables {
    pub fan_at: Vec<f32>,
    pub fan: Vec<f32>,
    pub lean_at: Vec<f32>,
    pub lean: Vec<f32>,
    pub steps: Vec<f32>,
    pub shrink: Vec<f32>,
    pub fade_at: [f32; 5],
    pub fade: [f32; 5],
}

impl Tables {
    pub fn new() -> Tables {
        let mut out: Vec<f32> = (0..SPREAD.len()).map(|at| at as f32).chain(LEAVING.iter().map(|(at, _)| *at)).collect();
        out.sort_by(f32::total_cmp);
        let fan_at: Vec<f32> = out[1..].iter().rev().map(|at| -at).chain(out.iter().copied()).collect();
        let fan = fan_at.iter().map(|&at| sign(at) * spread_at(at.abs())).collect();
        let far = FAR_NEIGHBOURS as f32;
        let lean_at: Vec<f32> = (0..=FAR_NEIGHBOURS * TURN_POINTS * 2).map(|at| at as f32 / TURN_POINTS as f32 - far).collect();
        let lean = lean_at.iter().map(|&at| -sign(at) * turn_of(at.abs().min(far - 1.))).collect();
        let steps: Vec<f32> = (0..=FAR_NEIGHBOURS * 2).map(|at| at as f32 - far).collect();
        let shrink = steps.iter().map(|&at| SCALE[at.abs() as usize]).collect();
        Tables { fan_at, fan, lean_at, lean, steps, shrink, fade_at: [-far, -far + 1., 0., far - 1., far], fade: [0., 1., 1., 1., 0.] }
    }
}

impl Default for Tables {
    fn default() -> Self {
        Tables::new()
    }
}

/// JavaScript's Math.sign.
fn sign(value: f32) -> f32 {
    if value > 0. {
        1.
    } else if value < 0. {
        -1.
    } else {
        0.
    }
}

/// Reanimated's interpolate, clamped at both ends: straight between the points [at] gives,
/// [to] there.
pub fn interpolate(x: f32, at: &[f32], to: &[f32]) -> f32 {
    let last = at.len() - 1;
    if x <= at[0] {
        return to[0];
    }
    if x >= at[last] {
        return to[last];
    }
    let step = at.partition_point(|&point| point <= x).clamp(1, last);
    let (a, b) = (at[step - 1], at[step]);
    if b == a { to[step] } else { to[step - 1] + (to[step] - to[step - 1]) * (x - a) / (b - a) }
}

/// How far that sleeve reaches from the middle, in sleeves (HALF_SPAN): its centre [SPREAD] out,
/// and half of what is left of its width turned nearly on edge and shrunk.
pub fn half_span() -> f32 {
    SPREAD[FITS_TO] + 0.5 * SCALE[FITS_TO] * (turn_of(FITS_TO as f32).to_radians()).cos()
}

/// A sleeve's side for a rack [width] by [height], in whole pixels of [ratio] to a point and
/// floored (the picture and its reflection one picture read once): as large as the fan across and
/// the reflection under it allow.
pub fn card_size(width: f32, height: f32, ratio: f32) -> f32 {
    let along = (width - EDGE * 2.).max(0.);
    let across = (height - EDGE * 2.).max(0.);
    ((along / (half_span() * 2.)).min(across / (1. + MIRROR)) * ratio).floor() / ratio
}

/// Where a sleeve stands [away] records from where the rack is, the rack going at [lift] (nought
/// to one): how far across from the middle, as a share of a sleeve; how far turned, in degrees;
/// how large; how seen (the placed style).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stance {
    pub across: f32,
    pub turn: f32,
    pub scale: f32,
    pub opacity: f32,
}

pub fn stance(tables: &Tables, away: f32, lift: f32) -> Stance {
    let passing = interpolate(away, &[-1., 0., 1.], &[0., 1., 0.]);
    let back = 1. - lift * (1. - RECEDED) * passing;
    Stance {
        across: interpolate(away, &tables.fan_at, &tables.fan),
        turn: interpolate(away, &tables.lean_at, &tables.lean),
        scale: interpolate(away, &tables.steps, &tables.shrink) * back,
        opacity: interpolate(away, &tables.fade_at, &tables.fade),
    }
}

/// How fast the rack is going for a finger at [speed] points a second, nought to one: what draws
/// the record passing the front back (the pan's lift).
pub fn lift_of(speed: f32) -> f32 {
    (speed.abs() / 1000. / RECEDE_SPEED).min(1.)
}

/// Where a finger takes the rack: [grabbed] less how far it has gone in records, only a little
/// and against it past either end (onUpdate).
pub fn dragged(grabbed: f32, records: f32, last: f32) -> f32 {
    let at = grabbed - records;
    if at < 0. {
        at * PAST_END
    } else if at > last {
        last + (at - last) * PAST_END
    } else {
        at
    }
}

/// Where a finger let go at [velocity] points a millisecond toward the later records leaves the
/// rack, [here] when let go and a record [span] points of the finger (onEnd): the nearest record
/// for a slow release, else the one nearest where the throw would carry it but at least the next
/// its way; within the records there are.
pub fn thrown(here: f32, velocity: f32, span: f32, last: f32) -> f32 {
    thrown_round(here, velocity, span).clamp(0., last.max(0.))
}

/// [thrown] on a rack that goes round: wherever the throw carries it, past either
/// end as well, the records being the same again there.
pub fn thrown_round(here: f32, velocity: f32, span: f32) -> f32 {
    let mut target = js_round(here);
    if velocity.abs() >= STILL_SPEED {
        let reaches = js_round(here + velocity * THROW_REACH / span);
        target = if velocity > 0. { reaches.max((here - SQUARE_ENOUGH).ceil()) } else { reaches.min((here + SQUARE_ENOUGH).floor()) };
    }
    target
}

/// A glide to rest (glide): from where it set out to its record, over its length, eased one of
/// the phone's ways; the rack's going falling to nothing over the same time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glide {
    pub from: f32,
    pub to: f32,
    pub duration: f32,
    pub ease: Ease,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ease {
    /// There already: put there, the rack's going falling over 160 ms (withTiming's own ease).
    There,
    /// Slowing by the same share of its speed in every moment, [rate] times over (slide).
    Slowing { rate: f32 },
    /// Set out slower than that would arrive in time: gathering speed first, by a cubic whose
    /// slope at the start is [steep] (from standing, none).
    Cubic { steep: f32 },
}

impl Glide {
    /// A glide from [from] to rest on [target], setting out at [speed] records a millisecond its
    /// way, a record being [span] points of the finger (glide): at the speed it was let go at, so
    /// that letting go is not felt, and never past it nor back.
    pub fn new(from: f32, target: f32, speed: f32, span: f32) -> Glide {
        let way = (target - from).abs();
        if way < 0.001 {
            return Glide { from: target, to: target, duration: 160., ease: Ease::There };
        }
        let toward = (sign(target - from) * speed).max(0.);
        let sliding = SLOWING / (1. - (-SLOWING).exp());
        let mut duration = if toward > 0. { sliding * way / toward } else { f32::INFINITY };
        let mut rate = SLOWING;
        if duration > GLIDE_LONGEST || toward == 0. {
            duration = GLIDE_LONGEST.min(GLIDE_LEAST + way * span * GLIDE_PER_POINT);
            let steep = toward * duration / way;
            rate = if steep > 1.02 { steep } else { 0. };
            let mut round = 0;
            while round < 12 && rate > 0. {
                let left = (-rate).exp();
                let off = rate / (1. - left) - steep;
                let slope = (1. - left - rate * left) / ((1. - left) * (1. - left));
                rate = (rate - off / slope).max(0.05);
                round += 1;
            }
            if rate == 0. {
                return Glide { from, to: target, duration, ease: Ease::Cubic { steep } };
            }
        }
        Glide { from, to: target, duration, ease: Ease::Slowing { rate } }
    }

    /// How far through its way it is, nought to one, [x] of the way through its time.
    pub fn eased(&self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);
        match self.ease {
            Ease::There => 1.,
            Ease::Slowing { rate } => (1. - (-rate * x).exp()) / (1. - (-rate).exp()),
            Ease::Cubic { steep } => steep * (x * x * x - 2. * x * x + x) + (3. * x * x - 2. * x * x * x),
        }
    }

    /// Where the rack is [ms] into the glide.
    pub fn at(&self, ms: f32) -> f32 {
        if self.duration <= 0. || ms >= self.duration {
            return self.to;
        }
        self.from + (self.to - self.from) * self.eased(ms / self.duration)
    }

    /// How much of the rack's going is left [ms] into the glide, as a share of what it was:
    /// falling the way the rack slows (out-quad for the cubic, in-out-quad in 160 ms when there).
    pub fn lift_left(&self, ms: f32) -> f32 {
        let x = if self.duration <= 0. { 1. } else { (ms / self.duration).clamp(0., 1.) };
        let fallen = match self.ease {
            Ease::There => {
                if x < 0.5 {
                    2. * x * x
                } else {
                    1. - (2. - 2. * x) * (2. - 2. * x) / 2.
                }
            }
            Ease::Slowing { .. } => self.eased(x),
            Ease::Cubic { .. } => 1. - (1. - x) * (1. - x),
        };
        1. - fallen
    }

    /// How fast the rack is going [ms] into the glide, in records a millisecond its way: what a
    /// glide begun again from where this one is sets out at.
    pub fn speed(&self, ms: f32) -> f32 {
        if self.duration <= 0. || ms >= self.duration {
            return 0.;
        }
        let small = 1. / self.duration;
        let x = ms / self.duration;
        let slope = (self.eased((x + small).min(1.)) - self.eased(x)) / small;
        slope * (self.to - self.from) / self.duration
    }
}

/// Back to the first record, for Home (the phone's tab pressed again, backToStart): from further
/// off than [BACK_FROM] records, put that far from the start and slid the rest, setting out at its
/// fastest (out-cubic over [BACK_MS]).
pub fn back_from(position: f32) -> f32 {
    position.min(BACK_FROM)
}

/// Out-cubic, the way back to the start eases.
pub fn out_cubic(x: f32) -> f32 {
    let u = 1. - x.clamp(0., 1.);
    1. - u * u * u
}

/// A sleeve turned [turn] degrees and made [scale] of itself about its middle, seen through the
/// phone's camera [perspective] points off: where a point [x] across it from its middle (in
/// points of the unturned sleeve) lands across from that middle, and how tall the sleeve is
/// there as a share of its own height. Android turns a view about its middle with the camera
/// (rotationY), and moves it across by the fan after (translationX), so the fan does not bend.
pub fn seen_at(x: f32, turn: f32, scale: f32, perspective: f32) -> (f32, f32) {
    let (sin, cos) = turn.to_radians().sin_cos();
    // Toward the eye positive: React Native's rotateY as CSS has it, a positive turn taking the
    // right edge away.
    let depth = -scale * x * sin;
    let w = 1. - depth / perspective;
    (scale * x * cos / w, scale / w)
}

/// Where the sleeve [away] from where the rack is reaches across, left and right of the rack's
/// middle, in points, for a sleeve [card] across seen through [perspective].
pub fn reach_of(tables: &Tables, away: f32, lift: f32, card: f32, perspective: f32) -> (f32, f32) {
    let place = stance(tables, away, lift);
    let middle = place.across * card;
    let (left, _) = seen_at(-card / 2., place.turn, place.scale, perspective);
    let (right, _) = seen_at(card / 2., place.turn, place.scale, perspective);
    (middle + left.min(right), middle + left.max(right))
}

/// The records seen with the rack at [position] going at [lift], of [count]: each that the fan
/// places at an opacity above none and that reaches in between [seen] (left and right of the
/// rack's middle, in points), for a sleeve [card] across seen through [perspective]; in the order
/// of their numbers.
///
/// Not the phone's [NEIGHBOURS] either side: the phone's frame is about as wide as nine show in,
/// a window may be wider, and the records past the ninth came out of nothing at its edge as the
/// rack moved. The fan's own end is the limit, as on the phone: the last of its
/// tables stands behind the one before it, faded to nothing, so that a record joining the rack
/// comes out from behind the end, and nothing past it is ever seen.
pub fn in_sight(tables: &Tables, position: f32, lift: f32, count: usize, card: f32, perspective: f32, seen: (f32, f32)) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let far = FAR_NEIGHBOURS as f32;
    let first = (position - far).ceil().max(0.) as usize;
    let last = ((position + far).floor().max(0.) as usize).min(count - 1);
    (first..=last)
        .filter(|&index| {
            let away = index as f32 - position;
            if stance(tables, away, lift).opacity <= 0. {
                return false;
            }
            let (left, right) = reach_of(tables, away, lift, card, perspective);
            right > seen.0 && left < seen.1
        })
        .collect()
}

/// The last step of the fan that is the phone's own, past which a rack going round goes on.
const FAN_LAST: f32 = (FAR_NEIGHBOURS - 1) as f32;
/// How much further each record past [FAN_LAST] stands, as a share of a sleeve: the fan's own last
/// step (SPREAD's 1.77 to 1.82, a little less than its 0.06 before it).
const FAN_ON: f32 = 0.06;
/// How many records a rack going round may reach either side at the most, seen from furthest off.
const ROUND_MOST: i64 = 400;
/// Past the fan, how small the records come down to at the furthest, as a share of the fan's last,
/// and how fast they go on getting smaller from it: as fast as the fan's last step (SCALE's 0.56
/// to 0.54, a share of 0.54 a record), slowing as they near that.
const TAIL_FLOOR: f32 = 0.55;
const TAIL_SHRINK: f32 = 0.02 / 0.54;

/// [stance] on a rack that goes round (seen from further off, the records go on to
/// the window's edges): the phone's fan as far as its last step, then on as it was going, none
/// faded out (the phone's fan ends in nothing at its eighteenth, a rack with no ends has nothing to
/// end in): as turned as the last, smaller still record by record, slowing towards [TAIL_FLOOR] of
/// it, and nearer together as they are smaller, at its spacing for a record its size. Past the fan
/// they had stood all at its last size and spacing, and the fan's few turning in front read apart
/// from a flat row beyond ("smooth it").
pub fn stance_round(tables: &Tables, away: f32, lift: f32) -> Stance {
    if away.abs() <= FAN_LAST {
        return stance(tables, away, lift);
    }
    let side = sign(away);
    let last = stance(tables, side * FAN_LAST, lift);
    let past = away.abs() - FAN_LAST;
    // Smaller by a share of what is left above the floor: as fast as the fan at first.
    let fall = (1. - TAIL_FLOOR) / TAIL_SHRINK;
    let left = (-past / fall).exp();
    let share = TAIL_FLOOR + (1. - TAIL_FLOOR) * left;
    // The spacing as the size, summed along the way.
    let along = TAIL_FLOOR * past + (1. - TAIL_FLOOR) * fall * (1. - left);
    Stance { across: last.across + side * along * FAN_ON, scale: last.scale * share, opacity: 1., ..last }
}

/// [reach_of] for [stance_round].
fn reach_round(tables: &Tables, away: f32, lift: f32, card: f32, perspective: f32) -> (f32, f32) {
    let place = stance_round(tables, away, lift);
    let middle = place.across * card;
    let (left, _) = seen_at(-card / 2., place.turn, place.scale, perspective);
    let (right, _) = seen_at(card / 2., place.turn, place.scale, perspective);
    (middle + left.min(right), middle + left.max(right))
}

/// [in_sight] on a rack that goes round: the places in sight either side of [position], past
/// either end as well (a place's record is its number round the records), out to the window's
/// edges however far off it is seen from ([stance_round]).
pub fn in_sight_round(tables: &Tables, position: f32, lift: f32, card: f32, perspective: f32, seen: (f32, f32)) -> Vec<i64> {
    let middle = position.round() as i64;
    let reaches = |place: i64| {
        let (left, right) = reach_round(tables, place as f32 - position, lift, card, perspective);
        right > seen.0 && left < seen.1
    };
    let mut first = middle;
    while first > middle - ROUND_MOST && reaches(first - 1) {
        first -= 1;
    }
    let mut last = middle;
    while last < middle + ROUND_MOST && reaches(last + 1) {
        last += 1;
    }
    (first..=last).filter(|&place| reaches(place)).collect()
}

/// The record at place [place] of a rack of [count] going round.
pub fn record_of(place: i64, count: usize) -> usize {
    if count == 0 { 0 } else { place.rem_euclid(count as i64) as usize }
}

/// How many records either side of the front have their pictures made as large as the front's:
/// as far as the one that comes to the front at the next record either way, and one more, so
/// that a sleeve passing the front is never drawn from less than it is seen at.
pub const FULL_SIZE: usize = 2;

/// How much taller than the fan makes it the camera draws a turned sleeve's near edge, at the
/// most: 1 / (1 - scale sin / 2 / distance), the third step's (0.83, 69 degrees, the camera the
/// phone's 900 points off its 210-point sleeve), 1.099.
pub const NEAR_EDGE: f32 = 1.1;

/// How wide a picture is made, past [FULL_SIZE], for how tall: turned to some sixty-eight
/// degrees or more, a sleeve there is drawn at most 0.4 of a pixel across for each it is drawn
/// down (scale cos / w², its near edge, half a record nearer than the third).
pub const ACROSS: f32 = 0.42;

/// The pixels a sleeve's picture is made at, across and down, [away] records from the front, for
/// a front sleeve [side] pixels across on the screen: the front's and those that come to it
/// next ([FULL_SIZE]) at its own; past them as tall as a sleeve is drawn half a record nearer
/// than the nearest of their band (a record half a record off its place is still its own), its
/// near edge taller ([NEAR_EDGE]), and [ACROSS] as wide. By bands, so that a record moved on by
/// one is made again only where it has gone into another; in sixteens.
pub fn picture_size(away: usize, side: f32) -> (u32, u32) {
    if away <= FULL_SIZE {
        let side = side.round().max(1.) as u32;
        return (side, side);
    }
    let sixteens = |pixels: f32| ((pixels / 16.).ceil().max(1.) * 16.) as u32;
    let nearest = match away {
        0..=6 => 3,
        7..=12 => 7,
        _ => 13,
    };
    let tall = side * (SCALE[nearest - 1] + SCALE[nearest]) / 2. * NEAR_EDGE;
    (sixteens(tall * ACROSS), sixteens(tall))
}

#[cfg(test)]
mod tests {
    /// Past the fan's end the records go on as they were going ("smooth it"):
    /// no step in their size or in the room between them where the fan ends, and smaller still
    /// with every record, nearer together as they are, never below the floor.
    #[test]
    fn the_rack_goes_on_past_its_fan_without_a_step() {
        let tables = Tables::new();
        let at = |away: f32| stance_round(&tables, away, 0.);
        let step = |from: f32| at(from + 1.).across - at(from).across;
        let shrink = |from: f32| at(from).scale - at(from + 1.).scale;
        // The last step of the fan, and the first past it, alike.
        assert!((step(FAN_LAST - 1.) - step(FAN_LAST)).abs() < 0.01, "{} then {}", step(FAN_LAST - 1.), step(FAN_LAST));
        assert!((shrink(FAN_LAST - 1.) - shrink(FAN_LAST)).abs() < 0.002, "{} then {}", shrink(FAN_LAST - 1.), shrink(FAN_LAST));
        let mut was = at(FAN_LAST);
        for record in 1..120 {
            let now = at(FAN_LAST + record as f32);
            assert!(now.scale < was.scale && now.across > was.across, "record {record} past the fan");
            assert!(now.scale >= at(FAN_LAST).scale * TAIL_FLOOR);
            assert_eq!(now.turn, was.turn);
            was = now;
        }
        assert!(step(FAN_LAST + 60.) < step(FAN_LAST), "nearer together further off");
    }

    use super::*;

    fn phone() -> serde_json::Value {
        serde_json::from_str(include_str!("../../data/flow.json")).expect("data/flow.json reads")
    }

    fn floats(value: &serde_json::Value) -> Vec<f32> {
        value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect()
    }

    fn close(a: f32, b: f64, what: &str) {
        assert!((a as f64 - b).abs() < 1e-4 * (1. + b.abs()), "{what}: {a} against {b}");
    }

    /// The fan's tables and its constants, as the phone's own source works them out.
    #[test]
    fn the_fan_is_the_phones() {
        let phone = phone();
        let tables = Tables::new();
        for (ours, theirs) in [
            (&tables.fan_at, "FAN_AT"),
            (&tables.fan, "FAN"),
            (&tables.lean_at, "LEAN_AT"),
            (&tables.lean, "LEAN"),
            (&tables.steps, "STEPS"),
            (&tables.shrink, "SHRINK"),
        ] {
            let theirs_values = floats(&phone["tables"][theirs]);
            assert_eq!(ours.len(), theirs_values.len(), "{theirs}");
            for (a, b) in ours.iter().zip(&theirs_values) {
                close(*a, *b as f64, theirs);
            }
        }
        assert_eq!(tables.fade_at.to_vec(), floats(&phone["tables"]["FADE_AT"]));
        assert_eq!(tables.fade.to_vec(), floats(&phone["tables"]["FADE"]));
        close(half_span(), phone["HALF_SPAN"].as_f64().unwrap(), "HALF_SPAN");
        let constants = &phone["constants"];
        for (name, ours) in [
            ("NEIGHBOURS", NEIGHBOURS as f32),
            ("FAR_NEIGHBOURS", FAR_NEIGHBOURS as f32),
            ("FAR_MOST", FAR_MOST),
            ("FAR_WIDE", FAR_WIDE),
            ("AHEAD", AHEAD as f32),
            ("SHARP", SHARP as f32),
            ("RAIL_STEP", RAIL_STEP),
            ("BACK_FROM", BACK_FROM),
            ("BACK_MS", BACK_MS),
            ("PERSPECTIVE", PERSPECTIVE),
            ("CAPTION_LIFT", CAPTION_LIFT),
            ("SQUARE_ENOUGH", SQUARE_ENOUGH),
            ("MIRROR", MIRROR),
            ("MIRROR_FROM", MIRROR_FROM),
        ] {
            close(ours, constants[name].as_f64().unwrap(), name);
        }
        for case in phone["captions"].as_array().unwrap() {
            close(caption_height(case[0].as_f64().unwrap() as f32), case[1].as_f64().unwrap(), "captionHeight");
        }
    }

    /// Each card's place, turn, size and opacity for where it is from the rack and how fast the
    /// rack goes, as the phone's placed style gives them; and a sleeve's size for its room.
    #[test]
    fn places_each_card_as_the_phone_does() {
        let phone = phone();
        let tables = Tables::new();
        for case in phone["stances"].as_array().unwrap() {
            let ours = stance(&tables, case["away"].as_f64().unwrap() as f32, case["lift"].as_f64().unwrap() as f32);
            for (field, value) in [("across", ours.across), ("turn", ours.turn), ("scale", ours.scale), ("opacity", ours.opacity)] {
                close(value, case[field].as_f64().unwrap(), &format!("{case} {field}"));
            }
        }
        for case in phone["cards"].as_array().unwrap() {
            let size = card_size(case["width"].as_f64().unwrap() as f32, case["height"].as_f64().unwrap() as f32, case["ratio"].as_f64().unwrap() as f32);
            close(size, case["card"].as_f64().unwrap(), &case.to_string());
        }
    }

    /// A finger dragging past the ends, letting go slow or thrown, and every glide's length and
    /// curve, as the phone's pan and glide work them out.
    #[test]
    fn moves_as_the_phones_finger_and_glide() {
        let phone = phone();
        for case in phone["drags"].as_array().unwrap() {
            let ours = dragged(case["grabbed"].as_f64().unwrap() as f32, case["records"].as_f64().unwrap() as f32, case["last"].as_f64().unwrap() as f32);
            close(ours, case["at"].as_f64().unwrap(), &case.to_string());
            close(lift_of(case["speed"].as_f64().unwrap() as f32), case["lift"].as_f64().unwrap(), &case.to_string());
        }
        for case in phone["throws"].as_array().unwrap() {
            let ours = thrown(
                case["here"].as_f64().unwrap() as f32,
                case["velocity"].as_f64().unwrap() as f32,
                case["span"].as_f64().unwrap() as f32,
                case["last"].as_f64().unwrap() as f32,
            );
            close(ours, case["target"].as_f64().unwrap(), &case.to_string());
        }
        for case in phone["glides"].as_array().unwrap() {
            let glide = Glide::new(
                case["from"].as_f64().unwrap() as f32,
                case["target"].as_f64().unwrap() as f32,
                case["speed"].as_f64().unwrap() as f32,
                case["span"].as_f64().unwrap() as f32,
            );
            let theirs = &case["glide"];
            if theirs["there"].as_bool() == Some(true) {
                assert_eq!(glide.ease, Ease::There, "{case}");
                continue;
            }
            close(glide.duration, theirs["duration"].as_f64().unwrap(), &format!("{case} duration"));
            for (x, y) in theirs["curve"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())) {
                close(glide.eased(x as f32), y, &format!("{case} at {x}"));
            }
            for (x, y) in theirs["lift"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())) {
                close(glide.lift_left(x as f32 * glide.duration), y, &format!("{case} lift at {x}"));
            }
        }
    }

    /// Turned, a sleeve's edge toward the middle goes back and its far edge comes nearer, the
    /// right-hand records facing left as the phone's do; square on it is as it is.
    #[test]
    fn a_sleeve_turned_away_faces_the_middle() {
        let (x, tall) = seen_at(100., 0., 1., PERSPECTIVE);
        assert_eq!((x, tall), (100., 1.));
        let right = Tables::new();
        let turn = stance(&right, 2., 0.).turn;
        assert!(turn < 0., "the right-hand records are turned the other way: {turn}");
        let (_, inner) = seen_at(-100., turn, 1., PERSPECTIVE);
        let (_, outer) = seen_at(100., turn, 1., PERSPECTIVE);
        assert!(outer > 1. && inner < 1., "{inner} {outer}");
    }

    /// Moved on a hundredth of a record at a time, in a box from a third of the fan wide to wider
    /// than all of it, every record that comes into sight comes in at the box's edge, no more of
    /// it in than it has moved, or from nothing, faded in at the fan's end behind the one before
    /// it: none appears out of nothing (the tenth came in whole at the edge).
    #[test]
    fn nothing_comes_out_of_nothing() {
        let tables = Tables::new();
        let card = 300.;
        let perspective = PERSPECTIVE * card / 210.;
        let step = 0.01;
        for half in [card, card * 1.6, card * 3.] {
            let mut was: Vec<usize> = Vec::new();
            let mut moved = 0;
            while moved <= 400 {
                let position = 30. + moved as f32 * step;
                let now = in_sight(&tables, position, 0., 100, card, perspective, (-half, half));
                for &index in now.iter().filter(|index| moved > 0 && !was.contains(index)) {
                    let away = index as f32 - position;
                    let (left, right) = reach_of(&tables, away, 0., card, perspective);
                    let (before, _) = reach_of(&tables, away + step, 0., card, perspective);
                    let shown = (right.min(half) - left.max(-half)).max(0.);
                    let travelled = (left - before).abs() + 0.5;
                    let opacity = stance(&tables, away, 0.).opacity;
                    assert!(shown <= travelled || opacity <= 2. * step, "record {away:.2} from the rack came in {shown:.1} points of it, at {opacity:.2}, in a box {half} either side");
                }
                was = now;
                moved += 1;
            }
        }
    }

    /// A box wider than the fan shows all of it, as many either side as the phone's tables place,
    /// and one as wide as the fan was nine either side shows less.
    #[test]
    fn as_many_either_side_as_the_fan_places() {
        let tables = Tables::new();
        let card = 300.;
        let perspective = PERSPECTIVE * card / 210.;
        let all = in_sight(&tables, 40., 0., 100, card, perspective, (-card * 3., card * 3.));
        assert_eq!(all, (23..=57).collect::<Vec<_>>(), "the front and seventeen either side, the eighteenth faded to nothing");
        let narrow = in_sight(&tables, 40., 0., 100, card, perspective, (-card * 1.4, card * 1.4));
        assert!(narrow.len() < all.len() && narrow.len() >= 2 * NEIGHBOURS + 1, "{}", narrow.len());
    }

    /// Every sleeve, wherever the rack is, is drawn from a picture at least as many pixels down
    /// and across as it is seen at: the camera's near edge as tall as it is drawn, and as many
    /// pixels across as the most it is stretched anywhere across it (the rack's sharp
    /// pictures were the 600-pixel cover drawn at up to twice that, and past the third the
    /// 128-pixel one, "pixellated").
    #[test]
    fn every_sleeve_is_drawn_from_enough_pixels() {
        let tables = Tables::new();
        for side in [200., 448., 900., 1600.] {
            let perspective = PERSPECTIVE * side / 210.;
            for (hundredths, index) in (0..=100).flat_map(|hundredths| (23usize..=57).map(move |index| (hundredths, index))) {
                let position = 40. + hundredths as f32 / 100.;
                // The front is the record nearest to where the rack is.
                let front = position.round() as usize;
                let away = index as f32 - position;
                let (wide, tall) = picture_size(index.abs_diff(front), side);
                let place = stance(&tables, away, 0.);
                let (mut most_tall, mut most_across) = (0f32, 0f32);
                for k in 0..=64 {
                    let x = (k as f32 / 64. - 0.5) * side;
                    let (here, high) = seen_at(x, place.turn, place.scale, perspective);
                    let (next, _) = seen_at(x + side / 64., place.turn, place.scale, perspective);
                    most_tall = most_tall.max(high * side);
                    most_across = most_across.max((next - here).abs() * 64.);
                }
                // The front's own picture is its size on the screen, pixel for pixel at rest;
                // passing the front, turned a little, its near edge is drawn up to a hundredth
                // taller, which is not seen.
                let enough = if index.abs_diff(front) <= FULL_SIZE { 0.985 } else { 0.995 };
                assert!(tall as f32 >= most_tall * enough, "{away} from the front of {side}: {tall} down for {most_tall:.0}");
                assert!(wide as f32 >= most_across * enough, "{away} from the front of {side}: {wide} across for {most_across:.0}");
            }
        }
    }
}

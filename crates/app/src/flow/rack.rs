//! The rack in the window (CoverFlow.tsx's component): where it is, in records, is one number,
//! moved by the pointer and by the glide that follows it, and every sleeve is placed from it in
//! the same frame (src/flow/maths.rs). A drag carries it a record for every [RAIL_STEP] of a
//! sleeve the pointer goes, past either end only a little; let go it glides on the way it was
//! going, to the next record for a slow release and further for a throw, slowing as anything
//! sliding to rest does. A click on a sleeve beside the one in front brings it to the front; on
//! the one in front, square on, opens its record (mid-glide it is first brought square). The
//! other button on the one in front chooses its songs, as a held row does; the wheel goes a
//! record a notch, the keys too (← →, Home and End); Ctrl and the wheel see the rack from further
//! off or nearer, its own pinch, more records either side. Held still (Hold the decoration
//! still), a glide is where it was going at once.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};

use super::maths::{
    AHEAD, BACK_MS, FAR_MOST, FAR_NEIGHBOURS, Glide, MIRROR, PERSPECTIVE, RAIL_STEP, SQUARE_ENOUGH, Tables, back_from, card_size, dragged,
    in_sight_round, lift_of, out_cubic, picture_size, seen_at, stance, stance_round, thrown, thrown_round,
};
use super::pictures::{Baked, Faces, Made, Maker, Wanted};
use crate::albums::Album;
use crate::mini::strip::Pace;
use crate::songs::Covers;
use crate::{AppWindow, Flow, Sleeve};

/// The side of the sleeve in front on the phone the rack was drawn for, in its points: a
/// Galaxy S24 held sideways, the rack between its bar and its tab rail. The camera stands as far off a
/// sleeve of the desktop's size as the phone's [PERSPECTIVE] does off one of this, so that the
/// fan is as steep (a camera at the phone's 900 points off a sleeve twice the size turned the
/// records further than the phone's, §5: a proportion is kept at the phone's size).
const PHONE_CARD: f32 = 210.;

/// How far the wheel turns for one notch, as Slint is told it (a line of the wheel is 60).
const NOTCH: f32 = 60.;
/// How much nearer or further a notch of Ctrl and the wheel sees the rack from: the first step of
/// the walls' pinch (wall.rs, STEP_AT).
const NOTCH_DISTANCE: f32 = 1.12;
/// How far off the rack is seen from as it first opens: as near as it goes, the covers as large
/// as the top of the page has room for, the record told under them.
const SEEN_FROM: f32 = 1.;
/// How many places are left empty where the rack's end meets its beginning: the fan's steps close
/// up away from the front, and one empty place there was hardly a gap.
const GAP: i64 = 3;
/// How far the pointer goes before a press is a drag, in points (the phone's activeOffsetX).
const DRAG_SLOP: f32 = 8.;

/// A pointer pressed on the rack: where across, where the rack was, and once it is a drag, where
/// the rack was taken from (`grabbed`).
#[derive(Clone, Copy)]
struct Press {
    x: f32,
    grabbed: Option<f32>,
}

/// The rack moving by itself: a glide (or the way back to the start, `back`), the rack's going
/// when it set out, and the frame it set out at, once one has come.
#[derive(Clone, Copy)]
struct Moving {
    glide: Glide,
    lift: f32,
    back: bool,
    began: Option<f32>,
}

pub struct Rack {
    window: Weak<AppWindow>,
    /// The record whose sleeve is being flown to its page, opened once it lands.
    opening: RefCell<Option<Album>>,
    tables: Tables,
    albums: RefCell<Vec<Album>>,
    /// Where the rack is, in records: a whole number is a record square on.
    position: Cell<f32>,
    /// How fast it is going, nought to one: the record passing the front is drawn back by it.
    lift: Cell<f32>,
    /// How near it is seen from, one to [FAR_MOST].
    distance: Cell<f32>,
    /// The record in front, and whether the rack is still.
    front: Cell<usize>,
    resting: Cell<bool>,
    moving: Cell<Option<Moving>>,
    press: Cell<Option<Press>>,
    pace: RefCell<Pace>,
    /// Its room across and through, and its sleeves' corner, as last told.
    room: Cell<(f32, f32, f32)>,
    /// The record it last came to rest on: where it starts when made again.
    kept: RefCell<Option<String>>,
    /// A search was typed: the records it narrows to come in from the first found, not from the
    /// one that was in front.
    from_start: Cell<bool>,
    wheel: Cell<f32>,
    covers: Rc<Covers>,
    made: RefCell<Made>,
    maker: Maker<Wanted>,
    sleeves: Rc<VecModel<Sleeve>>,
    /// The places drawn, in the order the sleeves are (furthest back first): a place is a
    /// record's number round the records, the rack going round (`record_of`).
    drawn: RefCell<Vec<i64>>,
    /// Whether the pictures' place was taken from the environment (`as_asked`).
    asked_for: Cell<bool>,
}

thread_local! {
    static RACK: RefCell<Option<Rc<Rack>>> = const { RefCell::new(None) };
}

fn with_rack<T>(work: impl FnOnce(&Rc<Rack>) -> T) -> Option<T> {
    RACK.with(|kept| kept.borrow().as_ref().map(work))
}

/// A sleeve made on the pictures' thread, come back to the window's.
fn made(key: String, baked: Baked) {
    with_rack(|rack| {
        rack.made.borrow_mut().put_sharp(key, baked.into_faces());
        rack.draw();
    });
}

impl Rack {
    fn last(&self) -> usize {
        self.albums.borrow().len().saturating_sub(1)
    }

    /// Whether the rack goes round: its end comes back to its beginning, a line
    /// where they meet, so that the room left of the first record holds the last ones. One record
    /// has nothing to go round to.
    fn round(&self) -> bool {
        self.albums.borrow().len() >= 2
    }

    /// [at] where the rack may be: anywhere going round, else within its records.
    fn within(&self, at: f32) -> f32 {
        if self.round() { at } else { at.clamp(0., self.last() as f32) }
    }

    /// The record at place [place], none at the empty places where the end meets the beginning:
    /// going round, a lap is the records and [GAP] places more, left empty (a gap
    /// says where it begins again, which a line over the covers said badly).
    fn record_at_place(&self, place: i64) -> Option<usize> {
        let count = self.albums.borrow().len();
        if !self.round() {
            return (place >= 0 && (place as usize) < count).then_some(place as usize);
        }
        let at = place.rem_euclid(count as i64 + GAP) as usize;
        (at < count).then_some(at)
    }

    /// Where a lap begins, for the lap [place] is in.
    fn lap_start(&self, place: i64) -> i64 {
        if !self.round() {
            return 0;
        }
        place - place.rem_euclid(self.albums.borrow().len() as i64 + GAP)
    }

    /// [target] off the empty places, on past them its [way].
    fn off_gap(&self, target: f32, way: f32) -> f32 {
        let mut at = target.round();
        let step = if way < 0. { -1. } else { 1. };
        if !self.round() || self.record_at_place(at as i64).is_some() {
            return target;
        }
        while self.record_at_place(at as i64).is_none() {
            at += step;
        }
        at
    }

    /// Where a sleeve [away] records from the rack's place stands: going round, the fan goes on to
    /// the window's edges ([stance_round]).
    fn stance_at(&self, away: f32) -> super::maths::Stance {
        if self.round() { stance_round(&self.tables, away, self.lift.get()) } else { stance(&self.tables, away, self.lift.get()) }
    }

    fn ratio(&self) -> f32 {
        self.window.upgrade().map_or(1., |window| window.window().scale_factor())
    }

    /// A sleeve's side for the room the rack has.
    fn card(&self) -> f32 {
        let (width, height, _) = self.room.get();
        card_size(width, height, self.ratio())
    }

    /// How far the pointer goes for a record as the rack is seen now: much further off, much
    /// further (span).
    fn span(&self) -> f32 {
        (self.card() * RAIL_STEP * self.distance.get().powf(2.6)).max(1.)
    }

    /// How many pixels across the sleeve in front is on the screen: its picture made at that,
    /// drawn pixel for pixel (made at a size of its own, the large cover's 600 or the window's
    /// in sixteens, it was drawn soft).
    fn side(&self) -> f32 {
        (self.card() * self.ratio() * self.distance.get()).round().clamp(16., 4096.)
    }

    /// Left and right of the rack's middle, in its points, as far as the window shows it, seen
    /// from as near as it is (its box is drawn scaled about its middle), and a point more.
    fn seen(&self) -> (f32, f32) {
        let half = self.room.get().0 / 2. / self.distance.get() + 1.;
        (-half, half)
    }

    fn still(&self) -> bool {
        self.window.upgrade().is_some_and(|window| window.global::<crate::Motion>().get_still())
    }

    /// [albums] on the rack: the record in front kept in front wherever it now is, else the one it
    /// last rested on, else the first; after a search typed, the first found.
    fn set_albums(&self, albums: Vec<Album>) {
        let from_start = self.from_start.replace(false);
        let was = if from_start {
            None
        } else {
            self.albums.borrow().get(self.front.get()).map(|album| album.key.clone()).or_else(|| self.kept.borrow().clone())
        };
        let same = {
            let now = self.albums.borrow();
            now.len() == albums.len() && now.iter().zip(&albums).all(|(a, b)| a.key == b.key)
        };
        *self.albums.borrow_mut() = albums;
        if same {
            self.draw();
            return;
        }
        let to = was.and_then(|key| self.albums.borrow().iter().position(|album| album.key == key)).unwrap_or(0);
        self.moving.set(None);
        self.lift.set(0.);
        self.position.set(to as f32);
        self.front.set(to);
        self.resting.set(true);
        self.come_to(to);
        self.as_asked();
        self.draw();
    }

    /// For pictures, once, where they ask: JUKEBOX_RACK_AT=<records> puts the rack there, part
    /// of the way between two records as it is seen mid-glide (a window that draws no frame
    /// cannot be pictured gliding); JUKEBOX_RACK_FROM=<share> sees it from that far off, as Ctrl
    /// and the wheel do.
    fn as_asked(&self) {
        if self.albums.borrow().is_empty() || self.asked_for.replace(true) {
            return;
        }
        let read = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<f32>().ok());
        if let Some(distance) = read("JUKEBOX_RACK_FROM") {
            self.distance.set(distance.clamp(FAR_MOST, 1.));
        }
        // JUKEBOX_RACK_FULL=1: the rack on the whole page, for pictures of it.
        if std::env::var_os("JUKEBOX_RACK_FULL").is_some() {
            if let Some(window) = self.window.upgrade() {
                window.global::<Flow>().set_full(true);
            }
        }
        if let Some(at) = read("JUKEBOX_RACK_AT") {
            let at = at.clamp(0., self.last() as f32);
            self.position.set(at);
            self.front.set(at.round() as usize);
            self.resting.set(at == at.round());
            // Its songs under it, as where a glide ends.
            self.come_to(self.front.get());
        }
        self.ask_pictures();
    }

    /// Where the rack is now: the record in front told, the sleeves drawn where they stand.
    fn draw(&self) {
        let Some(window) = self.window.upgrade() else { return };
        // Out of sight (no room): no sleeves, nothing held.
        if self.room.get().0 <= 0. {
            self.sleeves.set_vec(Vec::new());
            self.drawn.borrow_mut().clear();
            return;
        }
        let flow = window.global::<Flow>();
        let card = self.card();
        flow.set_card(card);
        flow.set_mirror(card * MIRROR);
        flow.set_perspective((PERSPECTIVE * card / PHONE_CARD).max(1.));
        flow.set_distance(self.distance.get());
        let front_place = self.position.get().round() as i64;
        // Passing the empty place, the record in front is the one before it still.
        if let Some(front) = self.record_at_place(front_place)
            && front != self.front.get()
        {
            self.front.set(front);
            self.ask_pictures();
        }
        let albums = self.albums.borrow();
        if let Some(album) = albums.get(self.front.get()) {
            flow.set_name(album.name.as_str().into());
            let by = [album.artist.clone(), album.year.map(|year| year.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            flow.set_by(by.into());
            flow.set_playing_here(crate::playing::playing_one_of(&album.tracks));
            flow.set_open_said(crate::words::library().rack.open.replace("{name}", &album.name).into());
        }
        // Every record the window shows, the furthest back first: those before the front from
        // the first, those after it from the last, the one in front over them all (zOf).
        let perspective = (PERSPECTIVE * card / PHONE_CARD).max(1.);
        let seen: Vec<i64> = in_sight_round(&self.tables, self.position.get(), self.lift.get(), card, perspective, self.seen())
            .into_iter()
            .filter(|&place| self.record_at_place(place).is_some())
            .collect();
        let order: Vec<i64> = seen
            .iter()
            .copied()
            .filter(|&place| place < front_place)
            .chain(seen.iter().copied().filter(|&place| place > front_place).rev())
            .chain(seen.contains(&front_place).then_some(front_place))
            .collect();
        let (_, _, radius) = self.room.get();
        let mut made = self.made.borrow_mut();
        let sleeves: Vec<Sleeve> = order
            .iter()
            .map(|&at| {
                let album = &albums[self.record_at_place(at).unwrap_or(0)];
                let place = self.stance_at(at as f32 - self.position.get());
                // From its picture, at whatever size it was last made until it is made at the
                // size it is seen at; until then from the lists' small cover.
                let faces: Faces = match made.sharp(&album.key) {
                    Some(faces) => faces.clone(),
                    None => {
                        let tracks = &album.tracks[..album.tracks.len().min(16)];
                        made.small(&album.key, &self.covers.of_any(tracks), radius / card.max(1.))
                    }
                };
                Sleeve {
                    face: faces.face,
                    mirror: faces.mirror,
                    across: place.across * card,
                    turn: place.turn,
                    scale: place.scale,
                    opacity: place.opacity,
                    said: [Some(album.name.clone()), album.artist.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ").into(),
                }
            })
            .collect();
        drop(made);
        let had = self.sleeves.row_count();
        if had == sleeves.len() {
            for (row, sleeve) in sleeves.into_iter().enumerate() {
                self.sleeves.set_row_data(row, sleeve);
            }
        } else {
            self.sleeves.set_vec(sleeves);
        }
        *self.drawn.borrow_mut() = order;
        flow.set_going(self.moving.get().is_some());
    }

    /// The pictures of the records in sight made at the size each is seen at
    /// ([picture_size]), the nearest to the front first, and of the phone's [AHEAD] more past
    /// either end of them, there by the time the rack reaches them (as far as the fan goes: past
    /// it nothing is seen); only those kept. Made at another size before, a picture is drawn
    /// until it is made again.
    fn ask_pictures(&self) {
        let albums = self.albums.borrow();
        // Out of sight (no room), nothing is made.
        if albums.is_empty() || self.room.get().0 <= 0. {
            self.maker.want(Vec::new());
            return;
        }
        let count = albums.len();
        let front = self.position.get().round() as i64;
        let card = self.card();
        let perspective = (PERSPECTIVE * card / PHONE_CARD).max(1.);
        let seen = in_sight_round(&self.tables, self.position.get(), 0., card, perspective, self.seen());
        let (first, last) = (seen.first().copied().unwrap_or(front), seen.last().copied().unwrap_or(front));
        let (mut first, mut last) = (first - AHEAD as i64, last + AHEAD as i64);
        if !self.round() {
            first = first.max(front - FAR_NEIGHBOURS as i64).max(0);
            last = last.min(front + FAR_NEIGHBOURS as i64).min(count as i64 - 1);
        }
        let side = self.side();
        let corner = self.room.get().2 / card.max(1.);
        let mut wanted = Vec::new();
        let mut kept = HashSet::new();
        let mut nearest: Vec<i64> = (first..=last).collect();
        nearest.sort_by_key(|place| place.abs_diff(front));
        for place in nearest {
            let Some(record) = self.record_at_place(place) else { continue };
            let album = &albums[record];
            // A record seen twice (a short rack going round) made once, at the nearer's size.
            if !kept.insert(album.key.as_str()) {
                continue;
            }
            let size = picture_size(place.abs_diff(front) as usize, side);
            if self.made.borrow().sharp(&album.key).is_some_and(|faces| faces.size == size) {
                continue;
            }
            let Some(track) = self.covers.standing_for(&album.tracks[..album.tracks.len().min(16)]).cloned() else { continue };
            wanted.push(Wanted { key: album.key.clone(), track, size, corner });
        }
        self.made.borrow_mut().keep_only(&kept);
        self.maker.want(wanted);
    }

    /// Come to rest on [index]: kept for when the rack is made again, the pictures about it.
    fn come_to(&self, index: usize) {
        self.resting.set(true);
        *self.kept.borrow_mut() = self.albums.borrow().get(index).map(|album| album.key.clone());
        self.ask_pictures();
        // Told under the rack, once it has stayed there a moment.
        if let (Some(window), Some(album)) = (self.window.upgrade(), self.albums.borrow().get(index).cloned()) {
            super::front::rested(&window, album);
        }
    }

    /// Glides to rest on [target] from wherever the rack is, setting out at [speed] records a
    /// millisecond its way; held still, there at once.
    fn glide_to(&self, target: f32, speed: f32) {
        let target = self.off_gap(self.within(target), target - self.position.get());
        if self.still() {
            self.moving.set(None);
            self.position.set(target);
            self.lift.set(0.);
            self.draw();
            if let Some(record) = self.record_at_place(target.round() as i64) {
                self.come_to(record);
            }
            return;
        }
        self.resting.set(false);
        let glide = Glide::new(self.position.get(), target, speed, self.span());
        self.moving.set(Some(Moving { glide, lift: self.lift.get(), back: false, began: None }));
        self.draw();
    }

    /// How fast the rack is going now its way, in records a millisecond: what a glide begun again
    /// sets out at, so that a key pressed while it goes is not felt as a stop.
    fn speed_now(&self, ms: Option<f32>) -> f32 {
        match (self.moving.get(), ms) {
            (Some(moving), Some(now)) if !moving.back => moving.glide.speed(now - moving.began.unwrap_or(now)),
            _ => 0.,
        }
    }

    /// One frame of a glide, [ms] on the window's clock.
    fn ticked(&self, ms: f32) {
        let Some(mut moving) = self.moving.get() else { return };
        let began = *moving.began.get_or_insert(ms);
        self.moving.set(Some(moving));
        let gone = ms - began;
        let glide = moving.glide;
        if moving.back {
            let x = (gone / BACK_MS).min(1.);
            self.position.set(glide.from + (glide.to - glide.from) * out_cubic(x));
            self.lift.set(moving.lift * (1. - (1. - (1. - x) * (1. - x))));
        } else {
            self.position.set(glide.at(gone));
            self.lift.set(moving.lift * glide.lift_left(gone));
        }
        let over = if moving.back { gone >= BACK_MS } else { gone >= glide.duration };
        if over {
            self.moving.set(None);
            self.position.set(glide.to);
            self.lift.set(0.);
            if let Some(record) = self.record_at_place(glide.to.round() as i64) {
                self.come_to(record);
            }
        }
        self.draw();
    }

    /// Back to the first record (Home; the phone's tab pressed again): from far along, put a few
    /// records from it and slid the rest, setting out at its fastest.
    fn to_start(&self) {
        // Going round, the first record's place nearest before where it is.
        let start = self.lap_start(self.position.get().round() as i64) as f32;
        if self.position.get() - start < 0.5 {
            return;
        }
        if self.still() {
            return self.glide_to(start, 0.);
        }
        self.resting.set(false);
        let from = start + back_from(self.position.get() - start);
        self.position.set(from);
        let lift = self.lift.get().max(0.6);
        let glide = Glide { from, to: start, duration: BACK_MS, ease: super::maths::Ease::There };
        self.moving.set(Some(Moving { glide, lift, back: true, began: None }));
        self.draw();
    }

    /// To the last record (End): going round, its place in the lap the rack is in.
    fn to_end(&self) {
        let start = self.lap_start(self.position.get().round() as i64);
        self.glide_to((start + self.last() as i64) as f32, 0.);
    }

    fn pressed(&self, x: f32) {
        // Taken from wherever it is, a glide stopped where it was.
        self.moving.set(None);
        self.lift.set(0.);
        self.press.set(Some(Press { x, grabbed: None }));
        *self.pace.borrow_mut() = Pace::default();
    }

    fn dragged(&self, x: f32, ms: f32) {
        let Some(mut press) = self.press.get() else { return };
        let speed = self.pace.borrow_mut().now(ms as f64, x as f64) as f32;
        let moved = x - press.x;
        let grabbed = match press.grabbed {
            Some(grabbed) => grabbed,
            None if moved.abs() > DRAG_SLOP => {
                let grabbed = self.position.get() + moved / self.span();
                press.grabbed = Some(grabbed);
                self.press.set(Some(press));
                self.resting.set(false);
                grabbed
            }
            None => return,
        };
        let at = if self.round() { grabbed - moved / self.span() } else { dragged(grabbed, moved / self.span(), self.last() as f32) };
        self.position.set(at);
        self.lift.set(lift_of(speed * 1000.));
        self.draw();
    }

    fn let_go(&self, x: f32, ms: f32) {
        let Some(press) = self.press.take() else { return };
        let pace = self.pace.borrow_mut().now(ms as f64, x as f64) as f32;
        match press.grabbed {
            // Points a millisecond toward the later records.
            Some(_) => {
                let velocity = -pace;
                let target = if self.round() {
                    thrown_round(self.position.get(), velocity, self.span())
                } else {
                    thrown(self.position.get(), velocity, self.span(), self.last() as f32)
                };
                self.glide_to(target, velocity / self.span());
            }
            // A touch that never moved: the click says where (`clicked`); or on nothing, the
            // nearest record.
            None => {}
        }
    }

    /// The record whose sleeve is at [x], [y] of the rack's box, the nearest first: what a click
    /// there reaches.
    fn record_at(&self, x: f32, y: f32) -> Option<i64> {
        let (width, height, _) = self.room.get();
        let card = self.card();
        let distance = self.distance.get();
        // Out of the rack seen from further off, about its middle.
        let x = width / 2. + (x - width / 2.) / distance;
        let y = height / 2. + (y - height / 2.) / distance;
        let middle_y = (height - card * MIRROR) / 2.;
        let perspective = PERSPECTIVE * card / PHONE_CARD;
        for &index in self.drawn.borrow().iter().rev() {
            let place = self.stance_at(index as f32 - self.position.get());
            if place.opacity <= 0. {
                continue;
            }
            let middle_x = width / 2. + place.across * card;
            let (left, _) = seen_at(-card / 2., place.turn, place.scale, perspective);
            let (right, _) = seen_at(card / 2., place.turn, place.scale, perspective);
            let (left, right) = (middle_x + left.min(right), middle_x + left.max(right));
            if x < left || x > right {
                continue;
            }
            // How tall it is where the point is across it: the point across the sleeve that lands
            // there found back (x' = s x cos / (1 + s x sin / P), for x).
            let (sin, cos) = place.turn.to_radians().sin_cos();
            let seen = x - middle_x;
            let local = seen / (place.scale * (cos - seen * sin / perspective)).max(1e-3);
            let (_, tall) = seen_at(local, place.turn, place.scale, perspective);
            if (y - middle_y).abs() <= card * tall / 2. {
                return Some(index);
            }
        }
        None
    }

    /// A click at [x], [y]: the record in front opens, square on (brought square first mid-glide);
    /// any other comes to the front (reach); on nothing, the nearest record.
    fn clicked(&self, x: f32, y: f32) {
        match self.record_at(x, y) {
            Some(place) if place == self.position.get().round() as i64 => self.open_front(),
            Some(place) => self.glide_to(place as f32, 0.),
            None => self.glide_to(self.position.get().round(), 0.),
        }
    }

    /// The record in front opened to its page, square on; else brought square.
    fn open_front(&self) {
        let at = self.position.get();
        if (at - at.round()).abs() >= SQUARE_ENOUGH {
            return self.glide_to(at.round(), 0.);
        }
        let album = self.record_at_place(at.round() as i64).and_then(|record| self.albums.borrow().get(record).cloned());
        let Some(album) = album else { return };
        // Its sleeve flown to the page's cover first (cover-flight.slint), the page opened once it
        // is there (`landed`); at once where the decoration is held still, or a flight is under way.
        let window = self.window.upgrade();
        match window {
            Some(window) if !self.still() && !window.global::<crate::CoverFlight>().get_flying() => {
                *self.opening.borrow_mut() = Some(album);
                window.global::<crate::Flow>().set_opening(true);
            }
            _ => crate::sections::open_record(album),
        }
    }

    /// The flown sleeve come down where the page has its cover: the page opened under it.
    fn landed(&self) {
        let album = self.opening.borrow_mut().take();
        if let Some(window) = self.window.upgrade() {
            window.global::<crate::Flow>().set_opening(false);
            window.global::<crate::CoverFlight>().set_flying(false);
        }
        if let Some(album) = album {
            crate::sections::open_record(album);
        }
    }

    /// The other button at [x], [y] on the rack, [window_at] in the window: the record in front,
    /// square on, its menu opened there (a menu, not choosing, which has its own
    /// button on the bar; Select is the menu's first entry).
    fn asked(&self, x: f32, y: f32, window_at: (f32, f32)) {
        let at = self.position.get();
        if (at - at.round()).abs() >= SQUARE_ENOUGH || self.record_at(x, y) != Some(at.round() as i64) {
            return;
        }
        let Some(window) = self.window.upgrade() else { return };
        let Some(record) = self.record_at_place(at.round() as i64) else { return };
        let Some(album) = self.albums.borrow().get(record).cloned() else { return };
        crate::album_menu::open(&window, album, Some(record), "rack", window_at);
    }

    /// A record [by] on, from where the rack is going (a key, a notch of the wheel).
    fn step(&self, by: i32, ms: Option<f32>) {
        let going = self.moving.get().filter(|moving| !moving.back).map(|moving| moving.glide.to).unwrap_or_else(|| self.position.get().round());
        let target = self.off_gap(self.within(going + by as f32), by as f32);
        if target == going && self.moving.get().is_none() {
            return;
        }
        let speed = self.speed_now(ms);
        self.glide_to(target, speed);
    }

    fn wheeled(&self, delta: f32) {
        let gathered = self.wheel.get() + delta;
        let notches = (gathered / NOTCH).trunc();
        self.wheel.set(gathered - notches * NOTCH);
        // The wheel turned down goes on to the later records, as a list goes down.
        if notches != 0. {
            self.step(-(notches as i32), None);
        }
    }

    /// Ctrl and the wheel, [notches] (up positive): seen nearer as the wheel turns up, further
    /// off as it turns down, between [FAR_MOST] and as it stands; nearly as it stands, as it
    /// stands (the pinch let go past 0.94): as many more records either side as the window then
    /// shows, each made again at the size it is now seen at.
    fn seen_from(&self, notches: f32) {
        // The whole page is one step nearer than the rack at its nearest in the top half, and one
        // step further from it is back there (it came back far smaller).
        if let Some(window) = self.window.upgrade() {
            let flow = window.global::<Flow>();
            if flow.get_full() {
                if notches < 0. {
                    flow.set_full(false);
                }
                return;
            }
            if notches > 0. && self.distance.get() >= 1. {
                flow.set_full(true);
                return;
            }
        }
        let mut distance = (self.distance.get() * NOTCH_DISTANCE.powf(notches)).clamp(FAR_MOST, 1.);
        if distance > 0.94 {
            distance = 1.;
        }
        self.distance.set(distance);
        self.draw();
        self.ask_pictures();
    }
}

/// The rack in [window], its sleeves read from [covers]; the window's Flow wired to it.
pub fn show(window: &AppWindow, covers: Rc<Covers>) {
    let cache = crate::playing::cache_folder();
    let root = crate::db::open(&crate::places::database()).map(|shared| crate::places::music(&shared)).unwrap_or_default();
    let rack = Rc::new(Rack {
        window: window.as_weak(),
        tables: Tables::new(),
        albums: RefCell::new(Vec::new()),
        position: Cell::new(0.),
        lift: Cell::new(0.),
        distance: Cell::new(SEEN_FROM),
        front: Cell::new(0),
        resting: Cell::new(true),
        moving: Cell::new(None),
        press: Cell::new(None),
        pace: RefCell::new(Pace::default()),
        room: Cell::new((0., 0., 0.)),
        kept: RefCell::new(None),
        from_start: Cell::new(false),
        wheel: Cell::new(0.),
        covers,
        made: RefCell::new(Made::default()),
        maker: super::pictures::maker(cache, root, made),
        sleeves: Rc::new(VecModel::default()),
        drawn: RefCell::new(Vec::new()),
        asked_for: Cell::new(false),
        opening: RefCell::new(None),
    });
    let flow = window.global::<Flow>();
    flow.set_sleeves(ModelRc::from(rack.sleeves.clone()));
    let words = crate::words::library();
    flow.set_empty_said(words.rack.no_albums.as_str().into());
    flow.set_open_hint(words.rack.open_hint.as_str().into());
    flow.set_bring_said(words.rack.bring_forward.as_str().into());
    flow.on_sized(|width, height, radius| {
        with_rack(|rack| {
            let was = rack.room.replace((width, height, radius));
            if was != (width, height, radius) {
                // Another corner, every sleeve made again; another size, each drawn as it was
                // until it is made at the new one.
                if was.2 != radius {
                    rack.made.borrow_mut().forget();
                }
                rack.draw();
                rack.ask_pictures();
            }
        });
    });
    flow.on_ticked(|ms| {
        with_rack(|rack| rack.ticked(ms));
    });
    flow.on_pressed(|x, _, _| {
        with_rack(|rack| rack.pressed(x));
    });
    flow.on_dragged(|x, _, ms| {
        with_rack(|rack| rack.dragged(x, ms as f32));
    });
    flow.on_let_go(|x, _, ms| {
        with_rack(|rack| rack.let_go(x, ms as f32));
    });
    flow.on_clicked(|x, y| {
        with_rack(|rack| rack.clicked(x, y));
    });
    flow.on_asked(|x, y, window_x, window_y| {
        with_rack(|rack| rack.asked(x, y, (window_x, window_y)));
    });
    flow.on_wheeled(|delta| {
        with_rack(|rack| rack.wheeled(delta));
    });
    flow.on_step(|by| {
        with_rack(|rack| rack.step(by, None));
    });
    flow.on_to_end(|last| {
        with_rack(|rack| if last { rack.to_end() } else { rack.to_start() });
    });
    flow.on_open_front(|| {
        with_rack(|rack| rack.open_front());
    });
    window.global::<crate::CoverFlight>().on_landed(|| {
        with_rack(|rack| rack.landed());
    });
    flow.on_name_pressed(|| {
        with_rack(|rack| {
            let album = rack.albums.borrow().get(rack.front.get()).cloned();
            if let Some(album) = album {
                crate::sections::open_record(album);
            }
        });
    });
    flow.on_by_pressed(|| {
        with_rack(|rack| {
            let artist = rack.albums.borrow().get(rack.front.get()).and_then(|album| album.artist.clone());
            if let Some(artist) = artist {
                crate::sections::go_to_artist(&artist);
            }
        });
    });
    RACK.with(|kept| *kept.borrow_mut() = Some(rack));
}

/// The records the rack shows, in its order.
pub fn set_albums(albums: Vec<Album>) {
    with_rack(|rack| rack.set_albums(albums));
}

/// The Library's tab pressed again over the rack (src/tabs.rs, the phone's `shelf.nearer()` and
/// `toStart()`): the whole page made the rack again, a rack seen from further off brought back as
/// near as it opens, and then back to its first record. Whether anything was left to do.
pub fn back_home() -> bool {
    with_rack(|rack| {
        if let Some(window) = rack.window.upgrade() {
            let flow = window.global::<Flow>();
            if flow.get_full() {
                flow.set_full(false);
                return true;
            }
        }
        if rack.distance.get() < SEEN_FROM - 0.001 {
            rack.distance.set(SEEN_FROM);
            rack.draw();
            rack.ask_pictures();
            return true;
        }
        let start = rack.lap_start(rack.position.get().round() as i64) as f32;
        if rack.position.get() - start < 0.5 {
            return false;
        }
        rack.to_start();
        true
    })
    .unwrap_or(false)
}

/// A search was typed: the records it narrows to are shown from the first found.
pub fn from_start() {
    with_rack(|rack| rack.from_start.set(true));
}

/// Ctrl and the wheel over the rack.
pub fn seen_from(notches: f32) {
    with_rack(|rack| rack.seen_from(notches));
}

/// The covers have changed: every sleeve made again.
pub fn covers_changed() {
    super::colours::covers_made();
    with_rack(|rack| {
        rack.made.borrow_mut().forget();
        rack.ask_pictures();
        rack.draw();
    });
}

/// The songs of the record at [row] of the rack, to be chosen.
pub fn songs_at(row: usize) -> Vec<crate::library::Track> {
    with_rack(|rack| rack.albums.borrow().get(row).map(|album| album.tracks.clone())).flatten().unwrap_or_default()
}

/// The record in front, and where the rack is (for the tests).
#[cfg(test)]
pub fn where_now() -> (usize, f32) {
    with_rack(|rack| (rack.front.get(), rack.position.get())).unwrap_or_default()
}

/// Where the middle of the sleeve at place [index] is in the rack's box (for the tests): a place
/// before the first record is one of the last, the rack going round.
#[cfg(test)]
pub fn sleeve_middle(index: i64) -> Option<(f32, f32)> {
    with_rack(|rack| {
        let (width, height, _) = rack.room.get();
        let card = rack.card();
        let place = rack.stance_at(index as f32 - rack.position.get());
        (width / 2. + place.across * card, (height - card * MIRROR) / 2.)
    })
}

#[cfg(test)]
#[path = "rack_tests.rs"]
mod tests;

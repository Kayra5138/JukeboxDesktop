//! The artists as a map on the window (the phone's ArtistMap.tsx; the Artists
//! view's second look): laid out by jukebox_logic::artist_map, kept as the phone keeps it (the
//! map and those moved by hand, each a setting of this computer's own), and gone about with the
//! mouse: dragged, the wheel or a pinch nearer or further, an artist clicked chosen, dragged
//! moved by hand, double-clicked opened; the lasso draws round some to shuffle them together.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use slint::{Color, ComponentHandle, Image, Model, ModelRc, SharedString, VecModel, Weak};

pub use jukebox_logic::artist_map::*;

use crate::artists::{Artist, UNKNOWN_ARTIST};
use crate::library::Track;
use crate::next::shuffle::{artist_key, spread_shuffle};
use crate::songs::Covers;
use crate::text::fold_for_match;
use crate::{AppWindow, MapBubble, MapDot, settings};

/// Whether the artists are a map or a list (the phone's own setting, each device its own).
pub const LOOK_SETTING: &str = "library:artistLook";
/// The map as last laid out, with what it was laid out from, and those moved by hand.
const LAYOUT_SETTING: &str = "library:artistMap";
const PINS_SETTING: &str = "library:artistMapPins";

/// The genres' colours, one after another (ArtistMap's PALETTE), and an artist of none's.
const PALETTE: [u32; 12] = [0xe57373, 0x64b5f6, 0x81c784, 0xffb74d, 0xba68c8, 0x4dd0e1, 0xf06292, 0xaed581, 0xffd54f, 0x7986cb, 0x4db6ac, 0xff8a65];
const NO_GENRE: u32 = 0x9e9e9e;
const MIN_SCALE: f64 = 0.05;
const MAX_SCALE: f64 = 3.;
/// How far a press goes before it is a drag and not a click.
const SLOP: f64 = 4.;
/// How near a click is to an artist's circle to be on them, on the screen.
const NEAR: f64 = 14.;

#[derive(Clone, Copy)]
struct View {
    tx: f64,
    ty: f64,
    s: f64,
}

/// A press on the map: where, the map's place then, the artist it went down on, and what it has
/// become since (a pan, or the artist moved by hand).
struct Press {
    x: f64,
    y: f64,
    from: View,
    node: Option<usize>,
    moved: bool,
    dragging: bool,
}

#[derive(Default)]
struct State {
    signature: String,
    layout: Option<ArtistMapLayout>,
    inputs: Vec<MapInput>,
    pins: HashMap<String, MapPin>,
    by_key: HashMap<String, Rc<Artist>>,
    faces: HashMap<String, Image>,
    /// Those whose face is their photograph, which a cover made does not take the place of.
    photographed: std::collections::HashSet<String>,
    size: (f64, f64),
    view: Option<View>,
    chosen: Option<usize>,
    genre: Option<String>,
    lassoed: Option<Vec<usize>>,
    lasso_on: bool,
    asking_back: bool,
    hover: Option<usize>,
    query: String,
    press: Option<Press>,
    /// The lasso's ring in the map's own measure, so that it goes with the map; closed once let go.
    ring: Vec<f64>,
    ring_closed: bool,
    pinch_from: Option<(View, f64, f64)>,
    /// Where the one moved by hand is now, on the map.
    lifted: Option<(usize, f64, f64)>,
    card_actions: Vec<&'static str>,
    chips: Vec<usize>,
    /// The nearness the lines were drawn for, in steps (the phone's `lod`).
    lod: f64,
    dots: Option<Rc<VecModel<MapDot>>>,
    bubbles: Option<Rc<VecModel<MapBubble>>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static WINDOW: RefCell<Option<Weak<AppWindow>>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

fn window() -> Option<AppWindow> {
    WINDOW.with(|window| window.borrow().as_ref().and_then(Weak::upgrade))
}

fn colour(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    signature: String,
    layout: ArtistMapLayout,
}

fn kept() -> Option<Kept> {
    settings::read(LAYOUT_SETTING).and_then(|json| serde_json::from_str(&json).ok())
}

fn keep(signature: &str, layout: &ArtistMapLayout) {
    let kept = Kept { signature: signature.to_string(), layout: layout.clone() };
    if let Ok(json) = serde_json::to_string(&kept) {
        settings::write(LAYOUT_SETTING, &json);
    }
}

fn read_pins() -> HashMap<String, MapPin> {
    settings::read(PINS_SETTING).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// The genre an artist is filed under: the one most of their songs name.
fn genre_of(artist: &Artist) -> Option<String> {
    most_named(artist.tracks.iter().map(|track| track.genre.as_deref()))
}

/// A photograph made small enough for a circle on the map, once for each file.
/// The photographs of the artists named ([key], [name]) where one is kept, read on a thread of
/// their own and put on the map in place of their covers all at once as they are ready; those
/// read before are put at once.
fn photos_in_background(names: Vec<(String, String)>) {
    std::thread::spawn(move || {
        let Ok(shared) = crate::db::open(&crate::settings::database()) else { return };
        let photos: Vec<(String, std::path::PathBuf)> = names
            .into_iter()
            .filter_map(|(key, name)| Some((key, crate::recap::photos::read(&shared, &name).flatten()?.path)))
            .collect();
        std::mem::drop(shared);
        let made: Vec<(String, std::path::PathBuf, Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>)> = photos
            .into_iter()
            .map(|(key, path)| {
                let pixels = if MADE_PATHS.lock().unwrap_or_else(|p| p.into_inner()).contains(&path) {
                    None
                } else {
                    crate::artist_tab::pixels_of(&path, PHOTO_SIDE)
                };
                (key, path, pixels)
            })
            .collect();
        let _ = slint::invoke_from_event_loop(move || {
            for (key, path, pixels) in made {
                if let Some(pixels) = pixels {
                    MADE.with(|kept| kept.borrow_mut().insert(path.clone(), Image::from_rgba8(pixels)));
                    MADE_PATHS.lock().unwrap_or_else(|p| p.into_inner()).insert(path.clone());
                }
                if let Some(face) = MADE.with(|kept| kept.borrow().get(&path).cloned()) {
                    with(|state| {
                        state.photographed.insert(key.clone());
                        state.faces.insert(key, face)
                    });
                }
            }
            if let Some(window) = window() {
                draw(&window);
            }
        });
    });
}

thread_local! {
    /// The photographs made for the map, by their file: each read once in a run.
    static MADE: RefCell<HashMap<std::path::PathBuf, Image>> = RefCell::default();
}

/// The files of the photographs made (MADE), for the reading thread to leave them be.
static MADE_PATHS: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// How many pixels across a photograph is made for the map: the biggest circle, near.
const PHOTO_SIDE: u32 = 192;

/// The map of [artists] on the window, their covers from [covers], those named as [query] says
/// lit: laid out once for a library and kept; a library changed since laid out from the map as
/// it was, everybody where they were.
pub fn show(window: &AppWindow, artists: &[Rc<Artist>], covers: &Rc<Covers>, query: &str) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    let inputs: Vec<MapInput> = artists
        .iter()
        .filter(|artist| artist.key != UNKNOWN_ARTIST)
        .map(|artist| MapInput {
            key: artist.key.clone(),
            name: artist.name.clone(),
            track_ids: artist.tracks.iter().map(|track| track.id.clone()).collect(),
            genre: genre_of(artist),
        })
        .collect();
    let signature = signature_of(&inputs);
    let changed = with(|state| state.signature != signature || state.layout.is_none());
    if changed {
        let pins = read_pins();
        let layout = match kept() {
            Some(kept) if kept.signature == signature && kept.layout.discs.is_some() => kept.layout,
            kept_before => {
                let previous = with(|state| state.layout.clone()).or(kept_before.map(|kept| kept.layout));
                let made = layout_artist_map(&inputs, LayoutOptions { previous: previous.as_ref(), pins: Some(&pins), iterations: None });
                keep(&signature, &made);
                // Where it was looked at, moved with the map by as much as everything on it moved.
                if let Some(offset) = made.offset {
                    with(|state| {
                        if let Some(view) = &mut state.view {
                            view.tx -= view.s * offset.x;
                            view.ty -= view.s * offset.y;
                        }
                    });
                }
                made
            }
        };
        let by_key: HashMap<String, Rc<Artist>> = artists.iter().map(|artist| (artist.key.clone(), artist.clone())).collect();
        // Their photograph where one is kept on this computer (the artist's tab and the recap look
        // them up), as the phone's map has them; otherwise the cover that stands for them.
        // Their covers first, and each photograph in its place once it has been read, off the
        // window's thread: read here, a few dozen photographs held the window for a tenth of a
        // second as the view was first opened (no stutter anywhere).
        let faces = layout
            .nodes
            .iter()
            .filter_map(|node| {
                let artist = by_key.get(&node.key)?;
                Some((node.key.clone(), covers.of_any(covers.sleeve_of(artist))))
            })
            .collect();
        let names: Vec<(String, String)> =
            layout.nodes.iter().filter_map(|node| Some((node.key.clone(), by_key.get(&node.key)?.name.clone()))).collect();
        photos_in_background(names);
        with(|state| {
            // Who was chosen or lassoed carried to the new map by who they are.
            let was: Vec<String> = state.layout.as_ref().map(|l| l.nodes.iter().map(|n| n.key.clone()).collect()).unwrap_or_default();
            let now: HashMap<&str, usize> = layout.nodes.iter().enumerate().map(|(i, n)| (n.key.as_str(), i)).collect();
            let carried = |index: usize| was.get(index).and_then(|key| now.get(key.as_str()).copied());
            state.chosen = state.chosen.and_then(carried);
            state.lassoed = state.lassoed.take().map(|held| held.into_iter().filter_map(carried).collect::<Vec<_>>()).filter(|held| !held.is_empty());
            state.hover = None;
            state.signature = signature;
            state.inputs = inputs;
            state.pins = pins;
            state.by_key = by_key;
            state.faces = faces;
            state.layout = Some(layout);
        });
    }
    // The map as it was, the library read again or its covers made: each face without a photograph
    // taken again from the covers as they are now, rather than kept as they were when it was laid
    // out (sleeves where the songs had pictures).
    if !changed {
        with(|state| {
            let refreshed: Vec<(String, Image)> = state
                .by_key
                .iter()
                .filter(|(key, _)| !state.photographed.contains(*key))
                .map(|(key, artist)| (key.clone(), covers.of_any(covers.sleeve_of(artist))))
                .collect();
            state.faces.extend(refreshed);
        });
    }
    let query_changed = with(|state| std::mem::replace(&mut state.query, query.to_string()) != query);
    draw(window);
    if query_changed {
        go_to_match();
    }
}

/// The map no longer shown (the list chosen): nothing held for it but where it was.
pub fn hidden() {
    with(|state| {
        state.press = None;
        state.lasso_on = false;
        state.ring.clear();
    });
}

/// The whole map in sight, a little in from the edges.
fn fit(state: &State) -> View {
    let (Some(layout), (width, height)) = (&state.layout, state.size) else { return View { tx: 0., ty: 0., s: 1. } };
    if width <= 0. || layout.width <= 0. {
        return View { tx: 0., ty: 0., s: 1. };
    }
    let s = (width / layout.width).min(height / layout.height).min(1.).max(MIN_SCALE);
    View { tx: (width - layout.width * s) / 2., ty: (height - layout.height * s) / 2., s }
}

/// The furthest off it may be: the whole of it in sight, a little smaller.
fn least_scale(state: &State) -> f64 {
    (fit(state).s * 0.8).max(MIN_SCALE)
}

/// [view] kept where the map's edge is never more than a quarter of the way in from the view's.
fn kept_in(state: &State, mut view: View) -> View {
    let Some(layout) = &state.layout else { return view };
    let (width, height) = state.size;
    let bounds = |size: f64, extent: f64| {
        let pad = size * 0.25;
        let (a, b) = (pad, size - pad - extent * view.s);
        (a.min(b), a.max(b))
    };
    let (low, high) = bounds(width, layout.width);
    view.tx = view.tx.clamp(low, high);
    let (low, high) = bounds(height, layout.height);
    view.ty = view.ty.clamp(low, high);
    view
}

fn view_of(state: &State) -> View {
    state.view.unwrap_or_else(|| fit(state))
}

/// The artist under ([x], [y]) on the view, the nearest where circles are close; None for none.
fn node_at(state: &State, x: f64, y: f64) -> Option<usize> {
    let layout = state.layout.as_ref()?;
    let view = view_of(state);
    let (wx, wy) = ((x - view.tx) / view.s, (y - view.ty) / view.s);
    let mut best: Option<(usize, f64)> = None;
    for (index, node) in layout.nodes.iter().enumerate() {
        let d = (node.x - wx).hypot(node.y - wy) - node.r;
        if d < NEAR / view.s && best.is_none_or(|(_, b)| d < b) {
            best = Some((index, d));
        }
    }
    best.map(|(index, _)| index)
}

/// Each genre's gathering of three and more, round those the map put there (not those moved by
/// hand elsewhere): its middle and how far it reaches.
fn bubbles_of(state: &State) -> Vec<(String, f64, f64, f64)> {
    let Some(layout) = &state.layout else { return Vec::new() };
    let mut members: Vec<(String, Vec<&MapNode>)> = Vec::new();
    for node in &layout.nodes {
        let Some(genre) = &node.genre else { continue };
        if state.pins.contains_key(&node.key) {
            continue;
        }
        match members.iter_mut().find(|(name, _)| name == genre) {
            Some((_, held)) => held.push(node),
            None => members.push((genre.clone(), vec![node])),
        }
    }
    members
        .into_iter()
        .filter(|(_, held)| held.len() >= 3)
        .map(|(genre, held)| {
            let count = held.len() as f64;
            let x = held.iter().map(|n| n.x).sum::<f64>() / count;
            let y = held.iter().map(|n| n.y).sum::<f64>() / count;
            let r = held.iter().map(|n| (n.x - x).hypot(n.y - y) + n.r).fold(0., f64::max) + 14.;
            (genre, x, y, r)
        })
        .collect()
}

fn bubble_at(state: &State, x: f64, y: f64) -> Option<(String, f64, f64, f64)> {
    let view = view_of(state);
    let (wx, wy) = ((x - view.tx) / view.s, (y - view.ty) / view.s);
    bubbles_of(state).into_iter().filter(|(_, bx, by, r)| (bx - wx).hypot(by - wy) <= *r).min_by(|a, b| a.3.total_cmp(&b.3))
}

fn matches_of(state: &State) -> Option<HashSet<usize>> {
    let wanted = fold_for_match(state.query.trim());
    let layout = state.layout.as_ref()?;
    if wanted.is_empty() {
        return None;
    }
    Some(layout.nodes.iter().enumerate().filter(|(_, n)| fold_for_match(&n.name).contains(&wanted)).map(|(i, _)| i).collect())
}

/// The chosen artist and everyone they share a song with.
fn lit_of(state: &State) -> HashSet<usize> {
    let mut near = HashSet::new();
    let (Some(chosen), Some(layout)) = (state.chosen, &state.layout) else { return near };
    near.insert(chosen);
    for link in &layout.links {
        if link.a == chosen {
            near.insert(link.b);
        }
        if link.b == chosen {
            near.insert(link.a);
        }
    }
    near
}

fn genre_colours(layout: &ArtistMapLayout) -> HashMap<String, Color> {
    layout.genres.iter().enumerate().map(|(index, genre)| (genre.name.clone(), colour(PALETTE[index % PALETTE.len()]))).collect()
}

/// The map drawn as things stand: its circles, bubbles and lines, where it is, and its card.
fn draw(window: &AppWindow) {
    let map = window.global::<crate::ArtistMap>();
    let words = crate::words::library().artist_map.clone();
    map.set_drawing_said(words.drawing.as_str().into());
    map.set_lasso_said(words.lasso.as_str().into());
    map.set_lasso_hint(words.lasso_hint.as_str().into());
    map.set_put_back_said(words.put_back_all.as_str().into());
    let drawn = with(|state| {
        let layout = state.layout.clone()?;
        let colours = genre_colours(&layout);
        let matches = matches_of(state);
        let lit = lit_of(state);
        let lassoed: Option<HashSet<usize>> = state.lassoed.as_ref().map(|held| held.iter().copied().collect());
        let dots: Vec<MapDot> = layout
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let (x, y) = match state.lifted {
                    Some((lifted, x, y)) if lifted == index => (x, y),
                    _ => (node.x, node.y),
                };
                let fade = if lassoed.as_ref().is_some_and(|held| !held.contains(&index)) || state.genre.as_ref().is_some_and(|g| node.genre.as_ref() != Some(g)) {
                    0.2
                } else if matches.as_ref().is_some_and(|m| !m.contains(&index)) || (state.chosen.is_some() && !lit.contains(&index)) {
                    0.59
                } else {
                    1.
                };
                let lifted = state.lifted.is_some_and(|(lifted, _, _)| lifted == index);
                MapDot {
                    x: x as f32,
                    y: y as f32,
                    r: node.r as f32,
                    cover: state.faces.get(&node.key).cloned().unwrap_or_default(),
                    colour: node.genre.as_ref().and_then(|g| colours.get(g).copied()).unwrap_or_else(|| colour(NO_GENRE)),
                    fade,
                    chosen: state.chosen == Some(index) || lifted,
                    named: state.chosen == Some(index) || state.hover == Some(index) || lifted,
                    name: node.name.as_str().into(),
                }
            })
            .collect();
        let bubbles: Vec<MapBubble> = bubbles_of(state)
            .into_iter()
            .map(|(genre, x, y, r)| MapBubble {
                x: x as f32,
                y: y as f32,
                r: r as f32,
                colour: colours.get(&genre).copied().unwrap_or_else(|| colour(NO_GENRE)),
                fade: if state.genre.as_ref().is_some_and(|g| *g != genre) { 0.25 } else { 1. },
            })
            .collect();
        Some((layout, dots, bubbles, view_of(state)))
    });
    let Some((_, dots, bubbles, view)) = drawn else {
        map.set_drawing(true);
        return;
    };
    map.set_drawing(false);
    put_view(window, view);
    let model = with(|state| state.dots.get_or_insert_with(|| Rc::new(VecModel::default())).clone());
    if model.row_count() != dots.len() {
        model.set_vec(dots);
    } else {
        for (index, dot) in dots.into_iter().enumerate() {
            if model.row_data(index).as_ref() != Some(&dot) {
                model.set_row_data(index, dot);
            }
        }
    }
    map.set_dots(ModelRc::from(model));
    let bubble_model = with(|state| state.bubbles.get_or_insert_with(|| Rc::new(VecModel::default())).clone());
    bubble_model.set_vec(bubbles);
    map.set_bubbles(ModelRc::from(bubble_model));
    draw_lines(window);
    draw_card(window);
    let (lasso_on, ring, closed, moved) = with(|state| (state.lasso_on, ring_of(&state.ring, state.ring_closed), state.ring_closed, !state.pins.is_empty()));
    map.set_lasso_on(lasso_on);
    map.set_ring(ring.into());
    map.set_ring_closed(closed);
    map.set_moved(moved);
}

/// The lasso's line through [points], open while it is being drawn and [closed] once let go.
fn ring_of(points: &[f64], closed: bool) -> String {
    if points.len() < 4 {
        return String::new();
    }
    let mut path = format!("M {:.1} {:.1}", points[0], points[1]);
    for pair in points[2..].chunks(2) {
        path.push_str(&format!(" L {:.1} {:.1}", pair[0], pair[1]));
    }
    if closed {
        path.push_str(" Z");
    }
    path
}

fn put_view(window: &AppWindow, view: View) {
    let map = window.global::<crate::ArtistMap>();
    let (width, height) = with(|state| state.size);
    map.set_tx(view.tx as f32);
    map.set_ty(view.ty as f32);
    map.set_scale(view.s as f32);
    // The box of the map in sight, the lines' own measure.
    map.set_view_x((-view.tx / view.s) as f32);
    map.set_view_y((-view.ty / view.s) as f32);
    map.set_view_width((width / view.s).max(1.) as f32);
    map.set_view_height((height / view.s).max(1.) as f32);
}

/// The lines, drawn again only for the nearness having come a step nearer or further, or for who
/// is chosen changing: from far off only those that say most.
fn draw_lines(window: &AppWindow) {
    let map = window.global::<crate::ArtistMap>();
    let lines = with(|state| {
        let layout = state.layout.as_ref()?;
        let view = view_of(state);
        state.lod = 1.4f64.powf((view.s.ln() / 1.4f64.ln()).round());
        let far = view.s < 0.6;
        let mut by_size: Vec<usize> = (0..layout.nodes.len()).collect();
        by_size.sort_by(|&a, &b| layout.nodes[b].songs.cmp(&layout.nodes[a].songs));
        let big: HashSet<usize> = by_size.into_iter().take(12).collect();
        let dragging = state.lifted.map(|(index, _, _)| index);
        let mut paths = [String::new(), String::new(), String::new(), String::new()];
        let point = |index: usize| match state.lifted {
            Some((lifted, x, y)) if lifted == index => (x, y),
            _ => (layout.nodes[index].x, layout.nodes[index].y),
        };
        for link in &layout.links {
            let on = state.chosen.is_some_and(|c| link.a == c || link.b == c) || dragging.is_some_and(|d| link.a == d || link.b == d);
            if !on && far && link.weight <= 1 && !big.contains(&link.a) && !big.contains(&link.b) {
                continue;
            }
            if !on && state.genre.as_ref().is_some_and(|g| layout.nodes[link.a].genre.as_ref() != Some(g) || layout.nodes[link.b].genre.as_ref() != Some(g)) {
                continue;
            }
            let at = if on { 3 } else { (link.weight.clamp(1, 3) - 1) as usize };
            let ((ax, ay), (bx, by)) = (point(link.a), point(link.b));
            paths[at].push_str(&format!("M {ax:.1} {ay:.1} L {bx:.1} {by:.1} "));
        }
        let fade = if state.chosen.is_some() || matches_of(state).is_some() { 0.19 } else { 0.3 };
        Some((paths, fade))
    });
    let Some(([one, more, most, lit], fade)) = lines else { return };
    map.set_lines(one.into());
    map.set_lines_more(more.into());
    map.set_lines_most(most.into());
    map.set_lit(lit.into());
    map.set_lines_fade(fade);
}

/// The genre's name as words are written: each word's first letter large.
fn genre_said(genre: &str) -> String {
    let mut out = String::with_capacity(genre.len());
    let mut start = true;
    for c in genre.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace() || c == '-';
    }
    out
}

/// The songs of [members], each once, in the order they come.
fn songs_of(state: &State, members: &[usize]) -> Vec<Track> {
    let Some(layout) = &state.layout else { return Vec::new() };
    let mut seen = HashSet::new();
    members
        .iter()
        .filter_map(|&index| state.by_key.get(&layout.nodes[index].key))
        .flat_map(|artist| artist.tracks.iter())
        .filter(|track| seen.insert(track.id.clone()))
        .cloned()
        .collect()
}

/// Those of [members] by how many songs they have, the most first.
fn by_songs(state: &State, mut members: Vec<usize>) -> Vec<usize> {
    if let Some(layout) = &state.layout {
        members.sort_by(|&a, &b| layout.nodes[b].songs.cmp(&layout.nodes[a].songs));
    }
    members
}

/// The card at the foot: those moved by hand, those lassoed, the genre chosen, or the artist.
fn draw_card(window: &AppWindow) {
    let map = window.global::<crate::ArtistMap>();
    let words = crate::words::library().artist_map.clone();
    let common = crate::words::common();
    let card = with(|state| {
        let layout = state.layout.as_ref()?;
        let count = |members: &[usize]| format!("{} · {}", words.artists.say(members.len() as i64), common.tracks.say(songs_of(state, members).len() as i64));
        if state.asking_back {
            return Some((words.moved_by_hand.clone(), words.artists.say(state.pins.len() as i64), vec![("close", words.close.clone()), ("putBack", words.put_back.clone())], String::new(), Vec::new()));
        }
        if let Some(held) = &state.lassoed {
            let members = by_songs(state, held.clone());
            return Some((words.lasso_chosen.clone(), count(&members), vec![("close", words.close.clone()), ("shuffle", words.shuffle.clone())], String::new(), members));
        }
        if let Some(genre) = &state.genre {
            let members = by_songs(state, (0..layout.nodes.len()).filter(|&i| layout.nodes[i].genre.as_ref() == Some(genre)).collect());
            return Some((genre_said(genre), count(&members), vec![("close", words.close.clone()), ("shuffle", words.shuffle.clone())], String::new(), members));
        }
        let chosen = state.chosen?;
        let node = &layout.nodes[chosen];
        let albums = state.by_key.get(&node.key).map_or(0, |artist| artist.albums.len());
        let detail = [Some(common.tracks.say(node.songs as i64)), (albums > 0).then(|| common.albums.say(albums as i64)), node.genre.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let partners = by_songs(state, lit_of(state).into_iter().filter(|&i| i != chosen).collect());
        Some((node.name.clone(), detail, vec![("shuffle", words.shuffle.clone()), ("open", words.open.clone())], if partners.is_empty() { String::new() } else { words.with.clone() }, partners))
    });
    let Some((title, detail, actions, with_said, chips)) = card else {
        map.set_card(false);
        with(|state| {
            state.card_actions.clear();
            state.chips.clear();
        });
        return;
    };
    let names: Vec<SharedString> = with(|state| chips.iter().filter_map(|&i| state.layout.as_ref().map(|l| SharedString::from(l.nodes[i].name.as_str()))).collect());
    map.set_card(true);
    map.set_card_title(title.into());
    map.set_card_detail(detail.into());
    map.set_card_actions(ModelRc::new(VecModel::from(actions.iter().map(|(_, said)| SharedString::from(said.as_str())).collect::<Vec<_>>())));
    map.set_with(with_said.into());
    map.set_chips(ModelRc::new(VecModel::from(names)));
    with(|state| {
        state.card_actions = actions.iter().map(|(key, _)| *key).collect();
        state.chips = chips;
    });
}

/// [view] made the map's place, kept within its bounds, and the lines drawn again where the
/// nearness came a step nearer or further.
fn move_to(window: &AppWindow, view: View) {
    let (view, redraw) = with(|state| {
        let s = view.s.clamp(least_scale(state), MAX_SCALE);
        let view = kept_in(state, View { s, ..view });
        state.view = Some(view);
        let lod = 1.4f64.powf((s.ln() / 1.4f64.ln()).round());
        (view, (lod - state.lod).abs() > 1e-9)
    });
    put_view(window, view);
    if redraw {
        draw_lines(window);
    }
}

/// Nearer by [factor] about ([x], [y]) on the view, that point staying under the pointer.
fn zoom_about(window: &AppWindow, x: f64, y: f64, factor: f64) {
    let view = with(|state| view_of(state));
    let (wx, wy) = ((x - view.tx) / view.s, (y - view.ty) / view.s);
    let s = with(|state| (view.s * factor).clamp(least_scale(state), MAX_SCALE));
    move_to(window, View { tx: x - wx * s, ty: y - wy * s, s });
}

/// [index] brought to the middle of the view, at least as near as [nearer].
fn go_to(window: &AppWindow, index: usize, nearer: f64) {
    let Some((node, view, (width, height))) = with(|state| Some((state.layout.as_ref()?.nodes.get(index)?.clone(), view_of(state), state.size))) else { return };
    let s = view.s.max(nearer);
    move_to(window, View { tx: width / 2. - node.x * s, ty: height * 0.4 - node.y * s, s });
}

/// The best of those the search names (the most songs) brought into sight.
fn go_to_match() {
    let Some(window) = window() else { return };
    let best = with(|state| {
        let layout = state.layout.as_ref()?;
        matches_of(state)?.into_iter().max_by_key(|&i| layout.nodes[i].songs)
    });
    if let Some(best) = best {
        go_to(&window, best, 0.6);
    }
}

fn shuffle(window: &AppWindow, tracks: Vec<Track>) {
    if tracks.is_empty() {
        return;
    }
    let dealt = spread_shuffle(&tracks, |track: &Track| artist_key(track.artist.as_deref()), None, &mut crate::lists::smart::coin());
    crate::playing::play_list(window, dealt, 0);
}

fn open_page(index: usize) {
    let key = with(|state| state.layout.as_ref().and_then(|l| l.nodes.get(index)).map(|n| n.key.clone()));
    if let Some(key) = key {
        crate::sections::open_artist(&key);
    }
}

/// A click on the map: an artist chosen, a genre's bubble chosen and brought into sight, or what
/// was chosen let go.
fn tap_at(window: &AppWindow, x: f64, y: f64) {
    if let Some(hit) = with(|state| node_at(state, x, y)) {
        with(|state| {
            state.chosen = Some(hit);
            state.genre = None;
            state.lassoed = None;
            state.asking_back = false;
        });
        draw(window);
        return;
    }
    let bubble = with(|state| bubble_at(state, x, y));
    if let Some((genre, bx, by, r)) = bubble.filter(|(genre, ..)| with(|state| state.genre.as_ref() != Some(genre))) {
        with(|state| {
            state.chosen = None;
            state.genre = Some(genre);
            state.asking_back = false;
        });
        let (width, height) = with(|state| state.size);
        let room = (height - 150.).max(1.);
        let s = ((width * 0.92) / (r * 2.)).min((room * 0.92) / (r * 2.));
        draw(window);
        move_to(window, View { tx: width / 2. - bx * s, ty: room / 2. - by * s, s });
        return;
    }
    with(|state| {
        state.chosen = None;
        state.genre = None;
        state.asking_back = false;
    });
    draw(window);
}

/// A step back toward the whole map (Escape, the tab pressed again): the lasso put away, then
/// whoever or whatever is chosen let go, then the whole of it brought into sight; false once it
/// is all that, for the next step to be taken.
pub fn back() -> bool {
    let Some(window) = window() else { return false };
    if !window.global::<crate::Library>().get_map() || window.global::<crate::Library>().get_view() != 2 {
        return false;
    }
    let stepped = with(|state| {
        if state.lasso_on || state.lassoed.is_some() {
            state.lasso_on = false;
            state.lassoed = None;
            state.ring.clear();
            return true;
        }
        if state.chosen.is_some() || state.genre.is_some() || state.asking_back {
            state.chosen = None;
            state.genre = None;
            state.asking_back = false;
            return true;
        }
        false
    });
    if stepped {
        draw(&window);
        return true;
    }
    let (whole, now) = with(|state| (fit(state), view_of(state)));
    if (whole.tx - now.tx).abs() < 4. && (whole.ty - now.ty).abs() < 4. && (whole.s - now.s).abs() < 0.01 {
        return false;
    }
    move_to(&window, whole);
    true
}

/// The artist being moved by hand let go at ([x], [y]) on the map: kept there from the middle of
/// their genre, the rest where they were but for those they now lie on.
fn drop(window: &AppWindow, index: usize, x: f64, y: f64) {
    let made = with(|state| {
        let layout = state.layout.as_ref()?;
        let node = layout.nodes.get(index)?;
        let pin = pin_of(layout, node.genre.as_deref(), x, y)?;
        state.pins.insert(node.key.clone(), pin);
        // Nobody else moved but those they now lie on (put_by_hand).
        let made = put_by_hand(layout, index, x, y);
        if let Some(view) = &mut state.view {
            let offset = made.offset.unwrap_or_default();
            view.tx -= view.s * offset.x;
            view.ty -= view.s * offset.y;
        }
        keep(&state.signature, &made);
        state.layout = Some(made);
        Some(serde_json::to_string(&state.pins).unwrap_or_default())
    });
    with(|state| state.lifted = None);
    if let Some(pins) = made {
        settings::write(PINS_SETTING, &pins);
    }
    draw(window);
}

/// Everybody moved by hand put back, the map laid out anew.
fn put_back(window: &AppWindow) {
    settings::write(PINS_SETTING, "{}");
    with(|state| {
        state.pins.clear();
        state.asking_back = false;
        let made = layout_artist_map(&state.inputs, LayoutOptions::default());
        keep(&state.signature, &made);
        state.layout = Some(made);
        state.view = None;
    });
    draw(window);
}

/// The ring the lasso drew, let go and closed: those whose middle is inside it taken together.
fn ring_drawn(window: &AppWindow) {
    with(|state| {
        state.ring_closed = true;
        let ring = state.ring.clone();
        let points: Vec<(f64, f64)> = state.layout.as_ref().map(|l| l.nodes.iter().map(|n| (n.x, n.y)).collect()).unwrap_or_default();
        let inside = nodes_inside(&points, &ring);
        if inside.is_empty() {
            state.ring.clear();
            state.lassoed = None;
        } else {
            state.chosen = None;
            state.genre = None;
            state.lassoed = Some(inside);
        }
    });
    draw(window);
}

pub fn connect(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    let map = window.global::<crate::ArtistMap>();
    let weak = window.as_weak();
    map.on_sized(move |width, height| {
        let Some(window) = weak.upgrade() else { return };
        with(|state| state.size = (f64::from(width), f64::from(height)));
        let placed = with(|state| state.view.is_some());
        if placed {
            let view = with(|state| view_of(state));
            move_to(&window, view);
        } else {
            draw(&window);
        }
    });
    let weak = window.as_weak();
    map.on_down(move |x, y, _control| {
        let Some(window) = weak.upgrade() else { return };
        let (x, y) = (f64::from(x), f64::from(y));
        let lasso = with(|state| {
            if state.lasso_on {
                let view = view_of(state);
                state.ring = vec![(x - view.tx) / view.s, (y - view.ty) / view.s];
                state.ring_closed = false;
                state.lassoed = None;
                return true;
            }
            let from = view_of(state);
            let node = node_at(state, x, y);
            state.press = Some(Press { x, y, from, node, moved: false, dragging: false });
            false
        });
        if lasso {
            draw(&window);
        }
    });
    let weak = window.as_weak();
    map.on_moved_to(move |x, y| {
        let Some(window) = weak.upgrade() else { return };
        let (x, y) = (f64::from(x), f64::from(y));
        if with(|state| state.lasso_on) {
            let ring = with(|state| {
                let view = view_of(state);
                let (wx, wy) = ((x - view.tx) / view.s, (y - view.ty) / view.s);
                let n = state.ring.len();
                if n >= 2 && (state.ring[n - 2] - wx).hypot(state.ring[n - 1] - wy) * view.s < 3. {
                    return None;
                }
                state.ring.extend([wx, wy]);
                Some(ring_of(&state.ring, false))
            });
            if let Some(ring) = ring {
                window.global::<crate::ArtistMap>().set_ring(ring.into());
            }
            return;
        }
        enum Step {
            Nothing,
            Pan(View),
            Lift,
        }
        let step = with(|state| {
            let Some(press) = &mut state.press else { return Step::Nothing };
            let (dx, dy) = (x - press.x, y - press.y);
            if !press.moved && dx.hypot(dy) < SLOP {
                return Step::Nothing;
            }
            press.moved = true;
            if let Some(node) = press.node {
                let s = press.from.s;
                let start = state.layout.as_ref().map(|l| (l.nodes[node].x, l.nodes[node].y)).unwrap_or_default();
                let first = !press.dragging;
                press.dragging = true;
                state.lifted = Some((node, start.0 + dx / s, start.1 + dy / s));
                if first {
                    state.chosen = None;
                    state.genre = None;
                    state.hover = None;
                }
                return Step::Lift;
            }
            Step::Pan(View { tx: press.from.tx + dx, ty: press.from.ty + dy, s: press.from.s })
        });
        match step {
            Step::Nothing => {}
            Step::Pan(view) => move_to(&window, view),
            Step::Lift => draw(&window),
        }
    });
    let weak = window.as_weak();
    map.on_up(move |x, y| {
        let Some(window) = weak.upgrade() else { return };
        let (x, y) = (f64::from(x), f64::from(y));
        if with(|state| state.lasso_on && !state.ring.is_empty()) {
            ring_drawn(&window);
            return;
        }
        let Some(press) = with(|state| state.press.take()) else { return };
        if press.dragging {
            let lifted = with(|state| state.lifted);
            if let Some((index, wx, wy)) = lifted {
                drop(&window, index, wx, wy);
            }
            return;
        }
        if !press.moved {
            tap_at(&window, x, y);
        }
    });
    let weak = window.as_weak();
    map.on_hovered(move |x, y| {
        let Some(window) = weak.upgrade() else { return };
        let changed = with(|state| {
            let hover = node_at(state, f64::from(x), f64::from(y));
            std::mem::replace(&mut state.hover, hover) != hover
        });
        if changed {
            draw(&window);
        }
    });
    let weak = window.as_weak();
    map.on_wheeled(move |x, y, delta| {
        if let Some(window) = weak.upgrade() {
            // A notch of the wheel (120) a fifth nearer or further.
            zoom_about(&window, f64::from(x), f64::from(y), (f64::from(delta) / 120. * 1.2f64.ln()).exp());
        }
    });
    map.on_pinch_started(move |x, y| {
        with(|state| state.pinch_from = Some((view_of(state), f64::from(x), f64::from(y))));
    });
    let weak = window.as_weak();
    map.on_pinched(move |scale, x, y| {
        let Some(window) = weak.upgrade() else { return };
        let Some((from, fx, fy)) = with(|state| state.pinch_from) else { return };
        let s = from.s * f64::from(scale);
        let (wx, wy) = ((fx - from.tx) / from.s, (fy - from.ty) / from.s);
        move_to(&window, View { tx: f64::from(x) - wx * s, ty: f64::from(y) - wy * s, s });
    });
    let weak = window.as_weak();
    map.on_lasso(move || {
        let Some(window) = weak.upgrade() else { return };
        with(|state| {
            state.lasso_on = !state.lasso_on;
            state.ring.clear();
            state.lassoed = None;
            state.chosen = None;
            state.genre = None;
            state.asking_back = false;
        });
        draw(&window);
    });
    let weak = window.as_weak();
    map.on_put_back(move || {
        let Some(window) = weak.upgrade() else { return };
        with(|state| {
            state.chosen = None;
            state.genre = None;
            state.asking_back = true;
        });
        draw(&window);
    });
    map.on_card_title_pressed(|| {
        if let Some(chosen) = with(|state| (!state.asking_back && state.lassoed.is_none() && state.genre.is_none()).then_some(state.chosen).flatten()) {
            open_page(chosen);
        }
    });
    let weak = window.as_weak();
    map.on_card_action(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(action) = with(|state| state.card_actions.get(at as usize).copied()) else { return };
        match action {
            "close" => {
                with(|state| {
                    state.asking_back = false;
                    state.lassoed = None;
                    state.genre = None;
                    state.ring.clear();
                });
                draw(&window);
            }
            "putBack" => put_back(&window),
            "open" => {
                if let Some(chosen) = with(|state| state.chosen) {
                    open_page(chosen);
                }
            }
            "shuffle" => {
                let tracks = with(|state| {
                    if let Some(held) = state.lassoed.clone() {
                        state.lasso_on = false;
                        state.lassoed = None;
                        state.ring.clear();
                        return songs_of(state, &held);
                    }
                    if let Some(genre) = state.genre.clone() {
                        let members: Vec<usize> = state.layout.as_ref().map(|l| (0..l.nodes.len()).filter(|&i| l.nodes[i].genre.as_ref() == Some(&genre)).collect()).unwrap_or_default();
                        return by_songs(state, members).into_iter().flat_map(|i| songs_of(state, &[i])).collect();
                    }
                    state.chosen.map(|chosen| songs_of(state, &[chosen])).unwrap_or_default()
                });
                shuffle(&window, tracks);
                draw(&window);
            }
            _ => {}
        }
    });
    let weak = window.as_weak();
    map.on_chip(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(index) = with(|state| state.chips.get(at as usize).copied()) else { return };
        with(|state| {
            state.lasso_on = false;
            state.lassoed = None;
            state.genre = None;
            state.ring.clear();
            state.chosen = Some(index);
        });
        draw(&window);
        let nearer = with(|state| view_of(state).s.max(0.9));
        go_to(&window, index, nearer);
    });
}

#[cfg(test)]
mod tests {
    use slint::{ComponentHandle, Model};

    use crate::sections::View;
    use crate::{ArtistMap, Library};

    /// The Artists view's look button goes between the list and the map, kept; the map laid out
    /// with a circle for each artist; an artist clicked chosen, their card with Shuffle and Open;
    /// a step back lets them go; the wheel turns it nearer about the pointer.
    #[test]
    fn the_artists_are_a_map_to_go_about() {
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = crate::sections::zoom_tests::library(&folder, View::Artists, false);
        super::connect(&window);
        let library = window.global::<Library>();
        assert!(library.get_look_enabled());
        library.invoke_step_look();
        assert!(library.get_map());
        assert_eq!(crate::settings::read(super::LOOK_SETTING).as_deref(), Some("map"));
        let map = window.global::<ArtistMap>();
        map.invoke_sized(1000., 800.);
        let dots = map.get_dots();
        assert_eq!(dots.row_count(), 240, "a circle for each artist");
        assert!(!map.get_drawing());
        // An artist's middle, where it is on the view.
        let dot = dots.row_data(0).unwrap();
        let (x, y) = (map.get_tx() + dot.x * map.get_scale(), map.get_ty() + dot.y * map.get_scale());
        map.invoke_down(x, y, false);
        map.invoke_up(x, y);
        assert!(map.get_dots().row_data(0).unwrap().chosen);
        assert!(map.get_card());
        assert_eq!(map.get_card_title(), dot.name);
        assert_eq!(map.get_card_actions().row_count(), 2);
        assert!(super::back(), "the chosen let go");
        assert!(!map.get_card());
        let before = map.get_scale();
        map.invoke_wheeled(500., 400., 120.);
        assert!(map.get_scale() > before, "nearer");
        // The lasso round the first artist: open while it is drawn, closed once let go, and the
        // same ring on the map however near it is turned afterwards.
        map.invoke_lasso();
        assert!(map.get_lasso_on());
        let dot = map.get_dots().row_data(0).unwrap();
        let (cx, cy, r) = (map.get_tx() + dot.x * map.get_scale(), map.get_ty() + dot.y * map.get_scale(), dot.r * map.get_scale() + 20.);
        map.invoke_down(cx - r, cy - r, false);
        for (x, y) in [(cx + r, cy - r), (cx + r, cy + r), (cx - r, cy + r)] {
            map.invoke_moved_to(x, y);
        }
        assert!(!map.get_ring_closed() && !map.get_ring().is_empty(), "open while drawn");
        map.invoke_up(cx - r, cy + r);
        assert!(map.get_ring_closed(), "closed once let go");
        assert!(map.get_card(), "those inside taken together");
        let ring = map.get_ring();
        map.invoke_wheeled(500., 400., -120.);
        assert_eq!(map.get_ring(), ring, "the ring goes with the map");
        drop(sections);
        library.invoke_step_look();
        assert!(!library.get_map());
    }
}

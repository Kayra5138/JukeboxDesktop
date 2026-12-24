//! The artists as a map (the phone's lib/media/artistMap.ts; the Artists view's
//! second look on the desktop too): each a circle as big as how many songs they have, joined to
//! everyone they share a song with, and laid out so that what goes together is near -- the
//! artists of a genre gathered round its middle, the genres that share the most artists beside
//! one another, and anybody joined to somebody pulled towards them.
//!
//! Worked out here and not drawn here (crates/app/src/artist_map.rs): plain numbers in,
//! positions out, the same positions for the same library every time, so that the map is where
//! it was left.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub struct MapInput {
    pub key: String,
    pub name: String,
    /// The ids of their songs: two artists with one in common are joined.
    pub track_ids: Vec<String>,
    /// The genre they are filed under, or None for none.
    pub genre: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapNode {
    pub key: String,
    pub name: String,
    pub songs: usize,
    pub genre: Option<String>,
    pub r: f64,
    pub x: f64,
    pub y: f64,
}

/// Two artists who share [weight] songs, by their places in the nodes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MapLink {
    pub a: usize,
    pub b: usize,
    pub weight: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Disc {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Offset {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ArtistMapLayout {
    pub nodes: Vec<MapNode>,
    pub links: Vec<MapLink>,
    /// Where each genre's gathering is, and how far it spreads, for its name.
    pub genres: Vec<Disc>,
    /// Where each genre was set down to gather round, the artists of no genre under "": what an
    /// artist moved by hand is kept beside ([MapPin]), and what the map is laid out again from.
    #[serde(default)]
    pub discs: Option<Vec<Disc>>,
    pub width: f64,
    pub height: f64,
    /// How far everything was moved to start at nought with its margin, against where it was in
    /// the `previous` this was laid out from.
    #[serde(default)]
    pub offset: Option<Offset>,
}

/// An artist put somewhere by hand, kept as where they are from the middle of the genre they
/// were put beside -- not as a place on the map, which the map's laying out again moves about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapPin {
    pub genre: String,
    pub dx: f64,
    pub dy: f64,
}

/// How big an artist's circle is for how many songs they have.
pub fn radius_for(songs: usize) -> f64 {
    let songs = songs as f64;
    (16. + 8. * (songs.max(1.) - 1.).sqrt() + (songs - 1.).max(0.) * 0.2).min(90.)
}

/// Every pair of artists who share a song, and how many they share, in the order first met.
pub fn links_of(artists: &[MapInput]) -> Vec<MapLink> {
    let mut by_track: Vec<Vec<usize>> = Vec::new();
    let mut track_at: HashMap<&str, usize> = HashMap::new();
    for (index, artist) in artists.iter().enumerate() {
        for id in &artist.track_ids {
            match track_at.get(id.as_str()) {
                Some(&at) => by_track[at].push(index),
                None => {
                    track_at.insert(id, by_track.len());
                    by_track.push(vec![index]);
                }
            }
        }
    }
    let mut links: Vec<MapLink> = Vec::new();
    let mut link_at: HashMap<(usize, usize), usize> = HashMap::new();
    for held in by_track.iter().filter(|held| held.len() >= 2) {
        for i in 0..held.len() {
            for j in i + 1..held.len() {
                let (a, b) = (held[i].min(held[j]), held[i].max(held[j]));
                if a == b {
                    continue;
                }
                match link_at.get(&(a, b)) {
                    Some(&at) => links[at].weight += 1,
                    None => {
                        link_at.insert((a, b), links.len());
                        links.push(MapLink { a, b, weight: 1 });
                    }
                }
            }
        }
    }
    links
}

/// The genre most of [genres] name, folded to small letters, ties to the first met; None where
/// none is named.
pub fn most_named<'a>(genres: impl IntoIterator<Item = Option<&'a str>>) -> Option<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let (mut best, mut most) = (None, 0);
    for raw in genres {
        let Some(genre) = raw.map(|g| g.trim().to_lowercase()).filter(|g| !g.is_empty()) else { continue };
        let count = counts.entry(genre.clone()).or_default();
        *count += 1;
        if *count > most {
            most = *count;
            best = Some(genre);
        }
    }
    best
}

const GOLDEN: f64 = std::f64::consts::PI * (3. - 2.236_067_977_499_79);
const PAD: f64 = 3.;
/// How far, in an artist's own radii, one let go on top of somebody looks for a clear place.
const SEAT_REACH: f64 = 2.5;

/// What the map is laid out from besides the artists.
#[derive(Debug, Clone, Default)]
pub struct LayoutOptions<'a> {
    /// The map as it was before the library changed: laid out from it, with everybody where they
    /// were and only those new or changed found a place and let settle.
    pub previous: Option<&'a ArtistMapLayout>,
    /// Artists put somewhere by hand, by their key: held where they were put.
    pub pins: Option<&'a HashMap<String, MapPin>>,
    pub iterations: Option<usize>,
}

/// The map of [artists]: see the top of this file, and [LayoutOptions].
pub fn layout_artist_map(artists: &[MapInput], options: LayoutOptions) -> ArtistMapLayout {
    let no_pins = HashMap::new();
    let pins = options.pins.unwrap_or(&no_pins);
    // Laid out from before only where before knows where its genres were.
    let before = options.previous.filter(|previous| previous.discs.is_some());
    let iterations = options.iterations.unwrap_or(if before.is_some() { 40 } else { 160 });
    let links = links_of(artists);
    let mut nodes: Vec<MapNode> = artists
        .iter()
        .map(|artist| MapNode {
            key: artist.key.clone(),
            name: artist.name.clone(),
            songs: artist.track_ids.len(),
            genre: artist.genre.clone(),
            r: radius_for(artist.track_ids.len()),
            x: 0.,
            y: 0.,
        })
        .collect();
    if nodes.is_empty() {
        return ArtistMapLayout { nodes, links, discs: Some(Vec::new()), offset: Some(Offset::default()), ..ArtistMapLayout::default() };
    }

    // The genres, largest first; the artists filed under none gathered last, as one more.
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let name = node.genre.clone().unwrap_or_default();
        match groups.iter_mut().find(|(held, _)| *held == name) {
            Some((_, members)) => members.push(index),
            None => groups.push((name, vec![index])),
        }
    }
    let area = |members: &[usize], nodes: &[MapNode]| members.iter().map(|&i| (nodes[i].r + PAD).powi(2)).sum::<f64>();
    let mut order = groups.clone();
    order.sort_by(|a, b| {
        use std::cmp::Ordering;
        if a.0.is_empty() {
            return if b.0.is_empty() { Ordering::Equal } else { Ordering::Greater };
        }
        if b.0.is_empty() {
            return Ordering::Less;
        }
        let by_area = area(&b.1, &nodes) - area(&a.1, &nodes);
        if by_area != 0. { by_area.partial_cmp(&0.).unwrap_or(Ordering::Equal) } else { a.0.cmp(&b.0) }
    });

    // How many artists each pair of genres have joined across them.
    let mut genre_of: HashMap<usize, &str> = HashMap::new();
    for (name, members) in &order {
        for &i in members {
            genre_of.insert(i, name);
        }
    }
    let pair = |ga: &str, gb: &str| if ga < gb { (ga.to_string(), gb.to_string()) } else { (gb.to_string(), ga.to_string()) };
    let mut across: HashMap<(String, String), u32> = HashMap::new();
    for link in &links {
        let (ga, gb) = (genre_of.get(&link.a).copied().unwrap_or(""), genre_of.get(&link.b).copied().unwrap_or(""));
        if ga == gb {
            continue;
        }
        *across.entry(pair(ga, gb)).or_default() += link.weight;
    }
    let shared = |ga: &str, gb: &str| across.get(&pair(ga, gb)).copied().map_or(0, i64::from);

    // Each genre a disc big enough for its artists: from before, where it was then; a genre new
    // since, beside the one placed already it shares most with, round it to the first place
    // clear of every disc.
    let disc_before: HashMap<&str, &Disc> = before.and_then(|b| b.discs.as_ref()).map(|discs| discs.iter().map(|d| (d.name.as_str(), d)).collect()).unwrap_or_default();
    let mut placed: Vec<Disc> = Vec::new();
    for (name, members) in &order {
        let r = area(members, &nodes).sqrt() * 1.08 + 6.;
        if let Some(was) = disc_before.get(name.as_str()) {
            placed.push(Disc { name: name.clone(), x: was.x, y: was.y, r });
        }
    }
    for (name, members) in &order {
        if disc_before.contains_key(name.as_str()) {
            continue;
        }
        let r = area(members, &nodes).sqrt() * 1.08 + 6.;
        if placed.is_empty() {
            placed.push(Disc { name: name.clone(), x: 0., y: 0., r });
            continue;
        }
        let mut anchor = placed[0].clone();
        let mut best = -1;
        for other in &placed {
            let weight = shared(name, &other.name);
            if weight > best {
                best = weight;
                anchor = other.clone();
            }
        }
        let mut spot = (anchor.x + anchor.r + r, anchor.y);
        'search: for step in 0..4000 {
            let angle = step as f64 * GOLDEN;
            let distance = anchor.r + r + 4. + step as f64 * 2.;
            let (x, y) = (anchor.x + angle.cos() * distance, anchor.y + angle.sin() * distance);
            for other in &placed {
                if (other.x - x).hypot(other.y - y) < other.r + r + 4. {
                    continue 'search;
                }
            }
            spot = (x, y);
            break;
        }
        placed.push(Disc { name: name.clone(), x: spot.0, y: spot.1, r });
    }
    let centre_of: HashMap<String, Disc> = placed.iter().map(|disc| (disc.name.clone(), disc.clone())).collect();

    // Where each artist starts: held by hand, from the middle of the genre they were put beside;
    // from before, where they were; anybody new round their genre's middle.
    let mut fixed: HashSet<usize> = HashSet::new();
    let mut set: Vec<usize> = Vec::new();
    let mut is_set: HashSet<usize> = HashSet::new();
    let where_was: HashMap<&str, &MapNode> = before.map(|b| b.nodes.iter().map(|n| (n.key.as_str(), n)).collect()).unwrap_or_default();
    for (index, node) in nodes.iter_mut().enumerate() {
        if let Some(pin) = pins.get(&node.key) {
            if let Some(disc) = centre_of.get(&pin.genre) {
                node.x = disc.x + pin.dx;
                node.y = disc.y + pin.dy;
                fixed.insert(index);
                set.push(index);
                is_set.insert(index);
                continue;
            }
        }
        if let Some(was) = where_was.get(node.key.as_str()) {
            node.x = was.x;
            node.y = was.y;
            set.push(index);
            is_set.insert(index);
        }
    }
    for (name, members) in &order {
        let disc = &centre_of[name];
        let mut sorted = members.clone();
        sorted.sort_by(|&a, &b| nodes[b].songs.cmp(&nodes[a].songs).then_with(|| nodes[a].key.cmp(&nodes[b].key)));
        if before.is_none() {
            let mut spread = 0.;
            for (at, &i) in sorted.iter().enumerate() {
                spread += (nodes[i].r + PAD).powi(2);
                if is_set.contains(&i) {
                    continue;
                }
                let distance = spread.sqrt() * 0.95;
                nodes[i].x = disc.x + (at as f64 * GOLDEN).cos() * distance;
                nodes[i].y = disc.y + (at as f64 * GOLDEN).sin() * distance;
            }
            continue;
        }
        for &i in &sorted {
            if is_set.contains(&i) {
                continue;
            }
            'search: for step in 0..4000 {
                let distance = step as f64 * 3.;
                let (x, y) = (disc.x + (step as f64 * GOLDEN).cos() * distance, disc.y + (step as f64 * GOLDEN).sin() * distance);
                for &other in &set {
                    let o = &nodes[other];
                    if (o.x - x).hypot(o.y - y) < o.r + nodes[i].r + PAD {
                        continue 'search;
                    }
                }
                nodes[i].x = x;
                nodes[i].y = y;
                break;
            }
            set.push(i);
            is_set.insert(i);
        }
    }

    // Then let them settle: joined artists drawn together, each drawn to its genre, and none on
    // top of another; laid out from before, gently. Those held by hand do not move at all.
    let heat_from = if before.is_some() { 0.35 } else { 1. };
    let cell = 2. * (nodes.iter().map(|n| n.r).fold(f64::MIN, f64::max) + PAD);
    for round in 0..iterations {
        let heat = heat_from * (1. - round as f64 / iterations as f64);
        for link in &links {
            let (a, b) = (&nodes[link.a], &nodes[link.b]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let distance = match dx.hypot(dy) {
                d if d == 0. => 1.,
                d => d,
            };
            let want = a.r + b.r + 8.;
            let pull = ((distance - want) / distance) * (0.04 * f64::from(link.weight)).min(0.2) * heat;
            let (ax, ay) = (dx * pull, dy * pull);
            let (held_a, held_b) = (fixed.contains(&link.a), fixed.contains(&link.b));
            if held_a && held_b {
                continue;
            }
            let share = if held_a { 0. } else if held_b { 1. } else { b.r / (a.r + b.r) };
            nodes[link.a].x += ax * share;
            nodes[link.a].y += ay * share;
            nodes[link.b].x -= ax * (1. - share);
            nodes[link.b].y -= ay * (1. - share);
        }
        for (index, node) in nodes.iter_mut().enumerate() {
            if fixed.contains(&index) {
                continue;
            }
            let disc = &centre_of[node.genre.as_deref().unwrap_or("")];
            node.x += (disc.x - node.x) * 0.03 * heat;
            node.y += (disc.y - node.y) * 0.03 * heat;
        }
        // Overlaps pushed apart, each circle only against those in the cells round it.
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, node) in nodes.iter().enumerate() {
            grid.entry(((node.x / cell).floor() as i64, (node.y / cell).floor() as i64)).or_default().push(index);
        }
        for index in 0..nodes.len() {
            let (cx, cy) = ((nodes[index].x / cell).floor() as i64, (nodes[index].y / cell).floor() as i64);
            for gx in cx - 1..=cx + 1 {
                for gy in cy - 1..=cy + 1 {
                    let Some(others) = grid.get(&(gx, gy)) else { continue };
                    for &other in others {
                        if other <= index {
                            continue;
                        }
                        let (dx, dy) = (nodes[other].x - nodes[index].x, nodes[other].y - nodes[index].y);
                        let distance = dx.hypot(dy);
                        let want = nodes[index].r + nodes[other].r + PAD;
                        if distance >= want {
                            continue;
                        }
                        // Two in the same place are parted along a direction of their own.
                        let (ux, uy) = if distance > 0.01 {
                            (dx / distance, dy / distance)
                        } else {
                            (((index + other) as f64).cos(), ((index + other) as f64).sin())
                        };
                        let (held_a, held_b) = (fixed.contains(&index), fixed.contains(&other));
                        if held_a && held_b {
                            continue;
                        }
                        let push = want - distance;
                        let mine = if held_a { 0. } else if held_b { 1. } else { 0.5 };
                        nodes[index].x -= ux * push * mine;
                        nodes[index].y -= uy * push * mine;
                        nodes[other].x += ux * push * (1. - mine);
                        nodes[other].y += uy * push * (1. - mine);
                    }
                }
            }
        }
    }

    // Moved so that the map starts at nought, with a margin all round.
    let margin = 40.;
    let left = nodes.iter().map(|n| n.x - n.r).fold(f64::MAX, f64::min) - margin;
    let top = nodes.iter().map(|n| n.y - n.r).fold(f64::MAX, f64::min) - margin;
    for node in &mut nodes {
        node.x -= left;
        node.y -= top;
    }
    let discs: Vec<Disc> = placed.iter().map(|disc| Disc { name: disc.name.clone(), x: disc.x - left, y: disc.y - top, r: disc.r }).collect();
    let genres = discs
        .iter()
        .filter(|disc| !disc.name.is_empty())
        .map(|disc| {
            let members = groups.iter().find(|(name, _)| *name == disc.name).map(|(_, m)| m.as_slice()).unwrap_or(&[]);
            // Where its artists ended up, which is not quite where they started.
            let count = members.len().max(1) as f64;
            let x = members.iter().map(|&i| nodes[i].x).sum::<f64>() / count;
            let y = members.iter().map(|&i| nodes[i].y).sum::<f64>() / count;
            Disc { name: disc.name.clone(), x, y, r: disc.r }
        })
        .collect();
    ArtistMapLayout {
        width: nodes.iter().map(|n| n.x + n.r).fold(f64::MIN, f64::max) + margin,
        height: nodes.iter().map(|n| n.y + n.r).fold(f64::MIN, f64::max) + margin,
        nodes,
        links,
        genres,
        discs: Some(discs),
        offset: Some(Offset { x: -left, y: -top }),
    }
}

/// [layout] with the artist at [index] put down at ([x], [y]) by hand, and nobody else moved
/// (the whole map moved a little each time one was let go, laid out again round
/// them): let go on top of somebody, they sit in the nearest place clear of everyone within a
/// few of their own breadths, else where they were let go. The map
/// moved to start at nought again where they went past its edge, by `offset`.
pub fn put_by_hand(layout: &ArtistMapLayout, index: usize, x: f64, y: f64) -> ArtistMapLayout {
    let mut nodes = layout.nodes.clone();
    if index >= nodes.len() {
        return layout.clone();
    }
    let r = nodes[index].r;
    let clear = |px: f64, py: f64| nodes.iter().enumerate().all(|(other, n)| other == index || (n.x - px).hypot(n.y - py) >= n.r + r + PAD);
    // A place clear of everyone near by, or where they were let go, lying over whoever is there:
    // never far off, which would be a jump nobody asked for.
    let mut spot = (x, y);
    for step in 0..6000 {
        let distance = step as f64 * 1.5;
        if distance > SEAT_REACH * r {
            break;
        }
        let (px, py) = (x + (step as f64 * GOLDEN).cos() * distance, y + (step as f64 * GOLDEN).sin() * distance);
        if clear(px, py) {
            spot = (px, py);
            break;
        }
    }
    nodes[index].x = spot.0;
    nodes[index].y = spot.1;
    let margin = 40.;
    let left = (nodes.iter().map(|n| n.x - n.r).fold(f64::MAX, f64::min) - margin).min(0.);
    let top = (nodes.iter().map(|n| n.y - n.r).fold(f64::MAX, f64::min) - margin).min(0.);
    for node in &mut nodes {
        node.x -= left;
        node.y -= top;
    }
    let moved = |disc: &Disc| Disc { name: disc.name.clone(), x: disc.x - left, y: disc.y - top, r: disc.r };
    ArtistMapLayout {
        width: nodes.iter().map(|n| n.x + n.r).fold(layout.width - left, f64::max) + 0.,
        height: nodes.iter().map(|n| n.y + n.r).fold(layout.height - top, f64::max) + 0.,
        genres: layout.genres.iter().map(moved).collect(),
        discs: layout.discs.as_ref().map(|discs| discs.iter().map(moved).collect()),
        links: layout.links.clone(),
        offset: Some(Offset { x: -left, y: -top }),
        nodes,
    }
}

/// Where a node of [genre] at ([x], [y]) stands from the middle of its genre on [layout]: what is
/// kept of somebody put there by hand.
pub fn pin_of(layout: &ArtistMapLayout, genre: Option<&str>, x: f64, y: f64) -> Option<MapPin> {
    let genre = genre.unwrap_or("");
    let disc = layout.discs.as_ref()?.iter().find(|one| one.name == genre)?;
    Some(MapPin { genre: genre.to_string(), dx: x - disc.x, dy: y - disc.y })
}

/// Whether ([x], [y]) is inside the ring through [ring] -- x then y, point after point, closed
/// from the last back to the first -- by how many of its sides a line out to the right crosses.
pub fn inside_ring(ring: &[f64], x: f64, y: f64) -> bool {
    let count = ring.len() / 2;
    if count < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = count - 1;
    for i in 0..count {
        let (xi, yi, xj, yj) = (ring[i * 2], ring[i * 2 + 1], ring[j * 2], ring[j * 2 + 1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The places, among [points], of those inside [ring] (as for [inside_ring]).
pub fn nodes_inside(points: &[(f64, f64)], ring: &[f64]) -> Vec<usize> {
    points.iter().enumerate().filter(|(_, (x, y))| inside_ring(ring, *x, *y)).map(|(index, _)| index).collect()
}

/// What the map is laid out from, in a few characters (signatureOf): the artists, their genres,
/// and which songs are whose. The same library, the same signature.
pub fn signature_of(inputs: &[MapInput]) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    let mut feed = |text: &str| {
        for unit in text.encode_utf16() {
            hash ^= u32::from(unit);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    };
    for input in inputs {
        feed(&input.key);
        feed(input.genre.as_deref().unwrap_or(""));
        for id in &input.track_ids {
            feed(id);
        }
        feed("|");
    }
    format!("{}:{hash:x}", inputs.len())
}

#[cfg(test)]
mod tests;

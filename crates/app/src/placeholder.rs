//! Made-up songs and covers to fill the library until it reads the real one.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer, SharedString};

use crate::Song;

const SONGS: usize = 2000;
const COVERS: usize = 64;
const COVER_SIDE: u32 = 128;

/// Songs with made-up names and one of a few dozen made-up covers each.
pub fn songs() -> Vec<Song> {
    const WORDS: [&str; 16] = [
        "Night", "Glass", "River", "Summer", "Static", "Paper", "Golden", "Echo", "Neon",
        "Velvet", "Harbour", "Signal", "Orchard", "Comet", "Silver", "Hollow",
    ];
    const ARTISTS: [&str; 8] = [
        "The Lanterns", "Mira Sol", "Northbound", "Kite Theory", "Ada Vale", "Low Tide",
        "Paper Moons", "Okan Ersoy",
    ];
    let covers: Vec<Image> = (0..COVERS).map(cover).collect();
    (0..SONGS)
        .map(|i| {
            let seconds = 140 + (i * 37) % 160;
            Song {
                title: SharedString::from(format!(
                    "{} {} {}",
                    WORDS[i % 16],
                    WORDS[(i / 16 + 5) % 16],
                    i + 1
                )),
                artist: ARTISTS[(i * 7) % ARTISTS.len()].into(),
                length: format!("{}:{:02}", seconds / 60, seconds % 60).into(),
                cover: covers[(i * 13) % COVERS].clone(),
                progress: 0.,
                ..Song::default()
            }
        })
        .collect()
}

/// A cover drawn from its number: two colours across it and a disc, bright enough that the
/// glass has something to blur.
fn cover(n: usize) -> Image {
    let hue = (n as f32 * 137.5) % 360.0;
    let from = hsv(hue, 0.75, 0.95);
    let to = hsv((hue + 70.0) % 360.0, 0.85, 0.45);
    let disc = hsv((hue + 180.0) % 360.0, 0.6, 1.0);
    let side = COVER_SIDE as f32;
    let (cx, cy, r) = (side * (0.3 + (n % 5) as f32 * 0.1), side * 0.55, side * 0.28);
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(COVER_SIDE, COVER_SIDE);
    for (i, px) in pixels.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % COVER_SIDE) as f32, (i as u32 / COVER_SIDE) as f32);
        let t = (x + y) / (2.0 * side);
        let mut c = [0.0; 3];
        for k in 0..3 {
            c[k] = from[k] * (1.0 - t) + to[k] * t;
        }
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d < r {
            c = disc;
        }
        *px = Rgba8Pixel::new((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255);
    }
    Image::from_rgba8(pixels)
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}


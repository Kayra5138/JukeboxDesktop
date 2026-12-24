//! The rack's pictures: each record's sleeve with its corners cut round, and its reflection, the
//! same picture upside down, as tall as the phone's mirror and fading from under the sleeve into
//! whatever it stands on (the phone's Mirror and FadeView.kt: from 0.45 of the picture to none at
//! MIRROR of its height, eased out at both ends). Each is drawn whole, turned through the camera
//! by the window (an `Image`'s `rotation-y`, patches/slint-turned-image.patch), from a picture
//! as large as it is seen ([super::maths::picture_size]), made on a thread of its own, the
//! nearest to the front first; until then from the small cover the lists draw (the phone's small
//! copy while its picture comes).

use std::collections::HashMap;
use std::path::PathBuf;

use image::{RgbImage, RgbaImage};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use super::maths::{MIRROR, MIRROR_FROM};
pub use crate::covers::maker::Maker;
use crate::library::Track;

/// A sleeve's picture and its reflection's, as the window draws them, and the pixels the picture
/// was made at (across, down).
#[derive(Clone, Default)]
pub struct Faces {
    pub face: Image,
    pub mirror: Image,
    pub size: (u32, u32),
}

/// The pixels of a sleeve and its reflection, made off the window's thread.
pub struct Baked {
    face: SharedPixelBuffer<Rgba8Pixel>,
    mirror: SharedPixelBuffer<Rgba8Pixel>,
}

impl Baked {
    pub fn into_faces(self) -> Faces {
        let size = (self.face.width(), self.face.height());
        Faces { face: Image::from_rgba8(self.face), mirror: Image::from_rgba8(self.mirror), size }
    }
}

/// [picture] made [width] by [height] pixels (a sleeve turned on its edge is drawn narrower than
/// it is tall), its corners cut round by [corner] of its size, and its reflection under it.
pub fn bake(picture: &RgbImage, (width, height): (u32, u32), corner: f32) -> Baked {
    let (width, height) = (width.max(1), height.max(1));
    let sized = if picture.dimensions() == (width, height) {
        picture.clone()
    } else {
        image::imageops::resize(picture, width, height, image::imageops::FilterType::Triangle)
    };
    let radius = (corner * width as f32, corner * height as f32);
    let mut face = RgbaImage::new(width, height);
    for (x, y, pixel) in face.enumerate_pixels_mut() {
        let [r, g, b] = sized.get_pixel(x, y).0;
        *pixel = image::Rgba([r, g, b, (cornered(x, y, (width, height), radius) * 255.).round() as u8]);
    }
    // The reflection from the picture at half its size: seen through less than half of itself and
    // fading, it shows no more at its whole size, which was over a quarter of the rack's memory.
    let under = if width >= 64 && height >= 64 {
        image::imageops::resize(&face, width / 2, height / 2, image::imageops::FilterType::Triangle)
    } else {
        face.clone()
    };
    let (across, down) = under.dimensions();
    let rows = (down as f32 * MIRROR).round().max(1.) as u32;
    let mut mirror = RgbaImage::new(across, rows);
    for row in 0..rows {
        let shown = faded((row as f32 + 0.5) / (down as f32 * MIRROR));
        for x in 0..across {
            let [r, g, b, a] = under.get_pixel(x, down - 1 - row).0;
            mirror.put_pixel(x, row, image::Rgba([r, g, b, (a as f32 * shown).round() as u8]));
        }
    }
    let shared = |pixels: RgbaImage| {
        let (w, h) = pixels.dimensions();
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(pixels.as_raw(), w, h)
    };
    Baked { face: shared(face), mirror: shared(mirror) }
}

/// How much of a pixel at [x], [y] of a picture [size] is inside its corners cut [radius] round
/// (across, down: one curve on the screen however much narrower the picture is made): a pixel's
/// worth of edge, so that the curve is smooth.
fn cornered(x: u32, y: u32, (width, height): (u32, u32), (rx, ry): (f32, f32)) -> f32 {
    if rx <= 0. || ry <= 0. {
        return 1.;
    }
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (far_x, far_y) = (width as f32 - rx, height as f32 - ry);
    let cx = if px < rx { rx } else if px > far_x { far_x } else { return 1. };
    let cy = if py < ry { ry } else if py > far_y { far_y } else { return 1. };
    // How far out of the curve, in pixels of the picture's narrower way.
    let (dx, dy) = ((px - cx) / rx, (py - cy) / ry);
    let out = ((dx * dx + dy * dy).sqrt() - 1.) * rx.min(ry);
    (0.5 - out).clamp(0., 1.)
}

/// How much of the picture the reflection shows [at] of the way down the fade (FadeView: nine
/// stops, each its strength eased out at both ends as an alpha of 255, the gradient straight
/// between them, none past the last).
pub fn faded(at: f32) -> f32 {
    const STOPS: usize = 9;
    let alpha = |stop: usize| {
        let left = 1. - stop as f32 / (STOPS - 1) as f32;
        let eased = left * left * (3. - 2. * left);
        ((MIRROR_FROM * eased).clamp(0., 1.) * 255.).trunc()
    };
    let along = at.clamp(0., 1.) * (STOPS - 1) as f32;
    let stop = (along.floor() as usize).min(STOPS - 2);
    let part = along - stop as f32;
    (alpha(stop) + (alpha(stop + 1) - alpha(stop)) * part) / 255.
}

/// A picture to be made: a record by its key, the song whose cover it wears, the pixels it is
/// made at and its corner as a share of its size.
#[derive(Clone)]
pub struct Wanted {
    pub key: String,
    pub track: Track,
    pub size: (u32, u32),
    pub corner: f32,
}

/// The thread that makes the sleeves the rack wants, the nearest to the front first
/// (`covers::maker`), handing each sleeve made to [made] on the window's thread.
pub fn maker(cache: PathBuf, root: PathBuf, made: fn(String, Baked)) -> Maker<Wanted> {
    Maker::new("rack-pictures", move |wanted: Wanted| {
        let Some(picture) = crate::covers::at_least(&cache, &root, &wanted.track, wanted.size.1) else { return };
        let picture = picture.to_rgb8();
        let baked = bake(&picture, wanted.size, wanted.corner);
        drop(picture);
        let key = wanted.key;
        let _ = slint::invoke_from_event_loop(move || made(key, baked));
    })
}

/// The sleeves made, by record: kept for the records in sight and about them, let go of as the
/// rack leaves them; each drawn at whatever size it was last made until it is made again at the
/// size now wanted.
#[derive(Default)]
pub struct Made {
    sharp: HashMap<String, Faces>,
    small: HashMap<String, Faces>,
}

/// How many small sleeves are kept at once: a rack seen from far off and some.
const SMALL_KEPT: usize = 200;

impl Made {
    /// [key]'s sleeve made from its picture, at whatever size.
    pub fn sharp(&self, key: &str) -> Option<&Faces> {
        self.sharp.get(key)
    }

    /// [key]'s sleeve made from its picture, in place of any made before and of its small one.
    pub fn put_sharp(&mut self, key: String, faces: Faces) {
        self.small.remove(&key);
        self.sharp.insert(key, faces);
    }

    /// Only the sleeves of [kept] are kept, from their pictures or from the small covers: the
    /// rack holds the pictures of what it shows and of what it is about to.
    pub fn keep_only(&mut self, kept: &std::collections::HashSet<&str>) {
        self.sharp.retain(|key, _| kept.contains(key.as_str()));
        self.small.retain(|key, _| kept.contains(key.as_str()));
    }

    /// [key]'s sleeve from the small cover [cover] (the lists'), made now: a picture of a hundred
    /// and twenty-eight is made in no time; [corner] its corner as a share of its size.
    pub fn small(&mut self, key: &str, cover: &Image, corner: f32) -> Faces {
        if let Some(faces) = self.small.get(key) {
            return faces.clone();
        }
        let faces = match cover.to_rgb8() {
            Some(pixels) => {
                let side = pixels.width().max(1);
                let picture = RgbImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec()).unwrap_or_else(|| RgbImage::new(1, 1));
                bake(&picture, (side, side), corner).into_faces()
            }
            None => Faces::default(),
        };
        if self.small.len() >= SMALL_KEPT {
            self.small.clear();
        }
        self.small.insert(key.to_string(), faces.clone());
        faces
    }

    /// Every sleeve made again when next wanted (the covers changed, the corners).
    pub fn forget(&mut self) {
        self.sharp.clear();
        self.small.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pixels: &SharedPixelBuffer<Rgba8Pixel>, x: u32, y: u32) -> u8 {
        pixels.as_slice()[(y * pixels.width() + x) as usize].a
    }

    /// The reflection fades as FadeView fades it: 0.45 under the sleeve, none at its foot, eased.
    #[test]
    fn the_reflection_fades_as_the_phones() {
        assert!((faded(0.) - (0.45f32 * 255.).trunc() / 255.).abs() < 1e-6);
        assert_eq!(faded(1.), 0.);
        assert!(faded(0.25) > faded(0.5) && faded(0.5) > faded(0.75));
        let picture = RgbImage::from_pixel(40, 40, image::Rgb([200, 10, 10]));
        let baked = bake(&picture, (40, 40), 0.15);
        assert_eq!(alpha(&baked.face, 0, 0), 0, "a corner cut away");
        assert_eq!(alpha(&baked.face, 20, 20), 255);
        assert_eq!(baked.mirror.height(), (40. * MIRROR).round() as u32);
        assert!(alpha(&baked.mirror, 20, 0) > 100 && alpha(&baked.mirror, 20, baked.mirror.height() - 1) < 10);
    }

    /// A sleeve made half as wide as it is tall, to be drawn turned on its edge, has its corners
    /// cut as far down as the square one and half as far across: round again once drawn.
    #[test]
    fn a_narrow_sleeve_keeps_round_corners() {
        let picture = RgbImage::from_pixel(80, 80, image::Rgb([200, 10, 10]));
        let square = bake(&picture, (80, 80), 0.1);
        let narrow = bake(&picture, (40, 80), 0.1);
        // How far the cut goes along an edge: the pixels with nothing of the picture.
        let cut = |pixels: &SharedPixelBuffer<Rgba8Pixel>, down: bool| (0..20).take_while(|&k| if down { alpha(pixels, 0, k) == 0 } else { alpha(pixels, k, 0) == 0 }).count() as i32;
        assert!((cut(&narrow.face, true) - cut(&square.face, true)).abs() <= 2, "as far down");
        assert!((2 * cut(&narrow.face, false) - cut(&square.face, false)).abs() <= 2, "half as far across");
    }
}

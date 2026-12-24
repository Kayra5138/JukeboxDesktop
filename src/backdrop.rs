//! The themes' photographs (the phone's BACKDROP_PICTURES), each by its name with its file in
//! ui/backdrops and its maker in theme/credits.json (tests/assets.rs holds every picture to
//! having one), and the photograph cut to the window as the page shows it ([cut]).
//!
//! Cut here rather than drawn whole by the window (the photographs looked poor on
//! the computer): the window drew the file as it was, read from its pixels with a plain linear
//! filter, magnified where the file was a phone's upright picture and thinned without mipmaps
//! where it was larger than the window, and it held the whole decoded file however little of it
//! was seen. Cut here, it is made once at the window's own pixels with a sharp filter (halved
//! first while it is more than twice as large, so that nothing is skipped), drawn by the window
//! one pixel for one, and only the window's worth of it is held. A new file of the same name in
//! ui/backdrops is all a better photograph needs.

use skia_safe::{CubicResampler, Data, FilterMode, Image, MipmapMode, Paint, Rect, SamplingOptions};
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Where a wide window cuts its photograph down it: at its horizon, 72% of the way (the phone's
/// SIDEWAYS_AT); an upright one cuts it by its top.
pub const SIDEWAYS_AT: f32 = 0.72;

/// The photographs in ui/backdrops when the app was built, each by its name (build.rs).
static PICTURES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/backdrops.rs"));

/// The encoded photograph called [name], if the app was built with it. Those used with
/// their maker's permission are not under the GPL, so a copy of the source may be without them:
/// their themes then have a plain page.
pub fn bytes(name: &str) -> Option<&'static [u8]> {
    PICTURES.iter().find(|(called, _)| *called == name).map(|(_, bytes)| *bytes)
}

/// How a photograph is cut to a window [width] by [height] pixels: covering it, the least it can
/// and keep its shape; upright, across at [across] (a share of what is left over, below nought
/// the middle) by its top; wide, across its middle at its horizon.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cut {
    pub width: u32,
    pub height: u32,
    pub across: f32,
}

impl Cut {
    /// Where a picture [w] by [h] lies on the window, cut so: its left, top and scale.
    pub fn place(&self, w: f32, h: f32) -> (f32, f32, f32) {
        let (width, height) = (self.width as f32, self.height as f32);
        let scale = (width / w).max(height / h);
        let sideways = self.width > self.height;
        let across = if !sideways && self.across >= 0. { self.across } else { 0.5 };
        let down = if sideways { SIDEWAYS_AT } else { 0. };
        ((width - w * scale) * across, (height - h * scale) * down, scale)
    }
}

/// The photograph in [encoded] cut to [cut], pixel for pixel, premultiplied (opaque); `None`
/// where it cannot be read or the window has no size.
pub fn cut(encoded: &[u8], cut: Cut) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    if cut.width == 0 || cut.height == 0 {
        return None;
    }
    let mut picture = decoded(encoded, cut)?;
    // Halved, each pixel the mean of four, while it is more than twice what is drawn: the sharp
    // filter below reads four pixels across, which a picture thinned further would skip between.
    while picture.width() >= 2 && picture.height() >= 2 {
        let (_, _, scale) = cut.place(picture.width() as f32, picture.height() as f32);
        if scale >= 0.5 {
            break;
        }
        let (w, h) = (picture.width() / 2, picture.height() / 2);
        let mut half = skia_safe::surfaces::raster_n32_premul((w, h))?;
        let linear = SamplingOptions::new(FilterMode::Linear, MipmapMode::None);
        let whole = Rect::from_wh((w * 2) as f32, (h * 2) as f32);
        half.canvas().draw_image_rect_with_sampling_options(&picture, Some((&whole, skia_safe::canvas::SrcRectConstraint::Fast)), Rect::from_wh(w as f32, h as f32), linear, &Paint::default());
        picture = half.image_snapshot();
    }
    let (left, top, scale) = cut.place(picture.width() as f32, picture.height() as f32);
    let mut surface = skia_safe::surfaces::raster_n32_premul((cut.width as i32, cut.height as i32))?;
    let dst = Rect::from_xywh(left, top, picture.width() as f32 * scale, picture.height() as f32 * scale);
    // Catmull-Rom: as sharp as a cubic is without ringing round every edge.
    let sharp = SamplingOptions::from(CubicResampler::catmull_rom());
    surface.canvas().draw_image_rect_with_sampling_options(&picture, None, dst, sharp, &Paint::default());
    drop(picture);
    let info = skia_safe::ImageInfo::new((cut.width as i32, cut.height as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Premul, None);
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(cut.width, cut.height);
    surface.read_pixels(&info, pixels.make_mut_bytes(), (cut.width * 4) as usize, (0, 0)).then_some(())?;
    Some(pixels)
}

/// The picture in [encoded] decoded no larger than it needs to be for [cut]: a JPEG is read at an
/// eighth's step of its size (libjpeg's own scaling, as it decodes), the least that still covers
/// the window, so that a 3840-wide photograph for a 2560-wide window is never held whole
/// (33 MB for a moment at every theme put in, beside the rain's own).
fn decoded(encoded: &[u8], cut: Cut) -> Option<Image> {
    let data = Data::new_copy(encoded);
    let Some(mut codec) = skia_safe::Codec::from_data(data.clone()) else {
        return Image::from_encoded(data)?.make_raster_image(None, None);
    };
    let full = codec.dimensions();
    let (_, _, scale) = cut.place(full.width as f32, full.height as f32);
    let covers = |size: skia_safe::ISize| {
        let (_, _, more) = cut.place(size.width as f32, size.height as f32);
        more <= 1.0001
    };
    let size = (1..=8)
        .map(|eighths| codec.get_scaled_dimensions(eighths as f32 / 8.))
        .find(|&size| size.width as f32 >= full.width as f32 * scale.min(1.) - 0.5 && covers(size))
        .unwrap_or(full);
    let info = skia_safe::ImageInfo::new_n32_premul(size, None);
    codec.get_image(info, None).ok().or_else(|| Image::from_encoded(data)?.make_raster_image(None, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_photograph_is_cut_to_the_window() {
        assert!(!PICTURES.is_empty());
        for (name, bytes) in PICTURES {
            let pixels = cut(bytes, Cut { width: 320, height: 180, across: -1. }).unwrap();
            assert_eq!((pixels.width(), pixels.height()), (320, 180), "{name}");
            assert!(pixels.as_slice().iter().all(|p| p.a == 255), "{name}: the window shows through");
        }
        assert!(bytes("nothing").is_none());
    }

    #[test]
    fn it_is_cut_as_the_page_cuts_it() {
        // Wide: covering the window, across its middle, down at its horizon.
        let wide = Cut { width: 1600, height: 900, across: 0.2 };
        let (left, top, scale) = wide.place(1000., 1000.);
        assert_eq!(scale, 1.6);
        assert_eq!(left, 0.);
        assert!((top - (900. - 1600.) * SIDEWAYS_AT).abs() < 1e-3);
        let (left, _, _) = wide.place(3200., 900.);
        assert_eq!(left, -800., "a wide picture is cut across its middle");
        // Upright: by its top, across where the theme says.
        let upright = Cut { width: 900, height: 1600, across: 0.2 };
        let (left, top, _) = upright.place(1600., 1600.);
        assert_eq!(top, 0.);
        assert!((left - (900. - 1600.) * 0.2).abs() < 1e-3);
    }

    #[test]
    fn a_large_photograph_is_thinned_without_skipping() {
        // Fine stripes, a pixel each, thinned to an eighth: seen as their mean, not as whichever
        // stripe the filter happened to land on.
        let (w, h) = (1024u32, 512u32);
        let mut stripes = image::RgbImage::new(w, h);
        for (x, _, p) in stripes.enumerate_pixels_mut() {
            *p = if x % 2 == 0 { image::Rgb([255, 255, 255]) } else { image::Rgb([0, 0, 0]) };
        }
        let mut png = std::io::Cursor::new(Vec::new());
        stripes.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let pixels = cut(png.get_ref(), Cut { width: 128, height: 64, across: -1. }).unwrap();
        for p in pixels.as_slice() {
            assert!((p.r as i32 - 128).abs() < 12, "a stripe skipped to: {}", p.r);
        }
    }
}

//! The few ways the cards paint, on Skia as Android's Canvas paints: a colour from the phone's
//! `#rrggbb[aa]`, a fill, a stroke, a picture cut to a shape, a soft shadow.

use skia_safe::{BlurStyle, Canvas, Color, Image, MaskFilter, Paint, PaintStyle, Path, Point, RRect, Rect, SamplingOptions, Shader};

use crate::recap::colour::rgba;

/// A colour as the phone writes one.
pub fn colour(hex: &str) -> Color {
    let [r, g, b, a] = rgba(hex);
    Color::from_argb(a, r, g, b)
}

/// The same, as text is given it.
pub fn ink(hex: &str) -> [u8; 4] {
    rgba(hex)
}

/// White let partly through, as `rgba(255,255,255,a)`.
pub fn white(alpha: f32) -> Color {
    Color::from_argb((alpha * 255.0).round() as u8, 255, 255, 255)
}

pub fn black(alpha: f32) -> Color {
    Color::from_argb((alpha * 255.0).round() as u8, 0, 0, 0)
}

/// A fill, smoothed at its edges.
pub fn fill(colour: Color) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(colour);
    paint
}

/// A line of [width], its ends round.
pub fn stroke(colour: Color, width: f32) -> Paint {
    let mut paint = fill(colour);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint.set_stroke_cap(skia_safe::PaintCap::Round);
    paint.set_stroke_join(skia_safe::PaintJoin::Round);
    paint
}

/// Android's BlurMaskFilter radius as Skia's sigma (SkBlurMask::ConvertRadiusToSigma).
pub fn blur_of(radius: f32) -> MaskFilter {
    MaskFilter::blur(BlurStyle::Normal, 0.57735 * radius + 0.5, false).expect("a blur")
}

/// [image] filling [rect] as `contentFit="cover"` does, cut to [shape]; from its top where
/// [top] (`contentPosition="top"`: a face is nearer the top), from its middle otherwise.
pub fn picture_in(canvas: &Canvas, image: &Image, rect: Rect, shape: &Path, top: bool, alpha: f32) {
    canvas.save();
    canvas.clip_path(shape, None, true);
    let (w, h) = (image.width() as f32, image.height() as f32);
    let scale = (rect.width() / w).max(rect.height() / h);
    let (dw, dh) = (w * scale, h * scale);
    let x = rect.left + (rect.width() - dw) / 2.0;
    let y = if top { rect.top } else { rect.top + (rect.height() - dh) / 2.0 };
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_alpha_f(alpha);
    canvas.draw_image_rect_with_sampling_options(
        image,
        None,
        Rect::from_xywh(x, y, dw, dh),
        SamplingOptions::new(skia_safe::FilterMode::Linear, skia_safe::MipmapMode::Linear),
        &paint,
    );
    canvas.restore();
}

/// A rectangle of rounded corners as a path.
pub fn rounded(rect: Rect, radius: f32) -> Path {
    Path::rrect(RRect::new_rect_xy(rect, radius, radius), None)
}

/// A round as a path.
pub fn round(cx: f32, cy: f32, r: f32) -> Path {
    Path::circle((cx, cy), r, None)
}

/// A cover, or where there is none the empty square the phone draws: white let through, a hair
/// of a line round it (`styles.cover`, `coverEmpty`).
pub fn cover_or_empty(canvas: &Canvas, image: Option<&Image>, rect: Rect, radius: f32, hair: f32) {
    let shape = rounded(rect, radius);
    match image {
        Some(image) => {
            canvas.draw_path(&shape, &fill(white(0.12)));
            picture_in(canvas, image, rect, &shape, false, 1.0);
        }
        None => {
            canvas.draw_path(&shape, &fill(white(0.12)));
            let mut line = stroke(white(0.18), hair);
            line.set_stroke_cap(skia_safe::PaintCap::Butt);
            canvas.draw_path(&shape, &line);
        }
    }
}

/// The stops of a gradient as Skia's current API takes them.
fn stops_of(colours: &[Color], places: Option<&[f32]>, work: impl FnOnce(&skia_safe::gradient::Gradient) -> Option<Shader>) -> Option<Shader> {
    let colours: Vec<skia_safe::Color4f> = colours.iter().map(|c| skia_safe::Color4f::from(*c)).collect();
    let stops = skia_safe::gradient::Colors::new(&colours, places, skia_safe::TileMode::Clamp, None);
    work(&skia_safe::gradient::Gradient::new(stops, skia_safe::gradient::Interpolation::default()))
}

/// A gradient [from] one point [to] another (Android's LinearGradient, CLAMP).
pub fn linear((from, to): (Point, Point), colours: &[Color], places: Option<&[f32]>) -> Option<Shader> {
    stops_of(colours, places, |gradient| skia_safe::gradient::shaders::linear_gradient((from, to), gradient, None))
}

/// A gradient out from [centre] to [radius] (RadialGradient).
pub fn radial(centre: Point, radius: f32, colours: &[Color], places: Option<&[f32]>) -> Option<Shader> {
    stops_of(colours, places, |gradient| skia_safe::gradient::shaders::radial_gradient((centre, radius), gradient, None))
}

/// A gradient round [centre], from three o'clock clockwise, turned by [matrix] (SweepGradient).
pub fn sweep(centre: Point, colours: &[Color], places: Option<&[f32]>, matrix: Option<&skia_safe::Matrix>) -> Option<Shader> {
    stops_of(colours, places, |gradient| skia_safe::gradient::shaders::sweep_gradient(centre, (0.0, 360.0), gradient, matrix))
}

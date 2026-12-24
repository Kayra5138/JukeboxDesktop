//! What a card is drawn on, under everything else on it: the phone's CardGround.tsx, and the
//! patterns of its GroundView.kt over the gradient, line for line (the grooves of a record, the
//! period as a sound wave, large shapes, a halftone screen), placed by the card's album as the
//! phone places them (`KotlinRandom`).

use skia_safe::{Canvas, Color, Image, Paint, PaintStyle, Path, Point, Rect, Shader};

use super::paint::{colour, fill, picture_in};
use super::random::{KotlinRandom, seed_of};
use crate::recap::colour::{mix, with_alpha};
use crate::recap::ground::stripe_colours;
use crate::recap::palette::Stops;

/// How far out of focus a cover behind a card is, at a card 360 wide, and how much of the
/// card's colours lie over it.
const BLUR: f32 = 24.0;
const BLURRED_OVER: f64 = 0.72;

/// The card's colours as a gradient: corner to corner, or straight down with its darkest held to
/// [down] of the height, for a card with a picture across its top.
fn gradient(canvas: &Canvas, w: f32, h: f32, stops: &[String; 3], down: Option<f32>, alpha: f64) {
    let colours: Vec<Color> = stops.iter().map(|stop| colour(&with_alpha(stop, alpha))).collect();
    let (from, to, places) = match down {
        Some(down) => (Point::new(w * 0.5, 0.0), Point::new(w * 0.5, h), [0.0, down, 1.0]),
        None => (Point::new(w * 0.1, 0.0), Point::new(w, h), [0.0, 0.55, 1.0]),
    };
    let shader = super::paint::linear((from, to), colours.as_slice(), Some(&places[..]));
    let mut paint = Paint::default();
    paint.set_shader(shader);
    canvas.draw_rect(Rect::from_wh(w, h), &paint);
}

/// The ground of a card [w] by [h] (CardGround): [ground] as chosen, falling back to the gradient
/// where what it needs is missing.
#[allow(clippy::too_many_arguments)]
pub fn draw(canvas: &Canvas, w: f32, h: f32, ground: &str, stops: &Stops, down: Option<f32>, cover: Option<&Image>, stripes: &[f64], seed: &str, unit: f32) {
    gradient(canvas, w, h, stops, down, 1.0);
    match ground {
        "stripes" => {
            if stripes.iter().copied().fold(0.0, f64::max) <= 0.0 {
                return;
            }
            // One gradient across, each stripe's colour at the middle of its band, run softly
            // into the next; the ends held to the edges.
            let colours = stripe_colours(stripes, stops);
            let share = 1.0 / colours.len() as f32;
            let mut all: Vec<Color> = vec![colour(&colours[0]), colour(&colours[0])];
            all.extend(colours[1..].iter().map(|c| colour(c)));
            all.push(colour(&colours[colours.len() - 1]));
            let mut places = vec![0.0, 0.5 * share];
            places.extend((1..colours.len()).map(|at| (at as f32 + 0.5) * share));
            places.push(1.0);
            let shader =
                super::paint::linear((Point::new(0.0, h * 0.5), Point::new(w, h * 0.5)), all.as_slice(), Some(places.as_slice()));
            let mut paint = Paint::default();
            paint.set_shader(shader);
            canvas.draw_rect(Rect::from_wh(w, h), &paint);
        }
        "grooves" | "wave" | "shapes" | "dots" => {
            if ground == "wave" && !stripes.iter().any(|&each| each > 0.0) {
                return;
            }
            let pattern = Pattern {
                ink: colour(&mix(&stops[2], "#ffffff", 0.55)),
                shade: colour(&stops[0]),
                deep: colour(&mix(&stops[0], "#000000", 0.35)),
                values: stripes.iter().map(|&v| v as f32).collect(),
                seed: seed_of(seed),
            };
            pattern.draw(canvas, ground, w, h);
        }
        "blurred" => {
            let Some(cover) = cover else { return };
            canvas.save();
            let mut paint = Paint::default();
            paint.set_image_filter(skia_safe::image_filters::blur((BLUR * unit, BLUR * unit), skia_safe::TileMode::Clamp, None, None));
            canvas.save_layer(&skia_safe::canvas::SaveLayerRec::default().paint(&paint));
            picture_in(canvas, cover, Rect::from_wh(w, h), &Path::rect(Rect::from_wh(w, h), None), false, 1.0);
            canvas.restore();
            canvas.restore();
            gradient(canvas, w, h, stops, None, BLURRED_OVER);
        }
        _ => {}
    }
}

/// GroundView.kt's state: its colours, the period's listening and the album's number.
struct Pattern {
    ink: Color,
    shade: Color,
    deep: Color,
    values: Vec<f32>,
    seed: i32,
}

/// [colour] at [share] of full strength, as `Color.argb((share * 255).toInt(), …)`.
fn alpha(colour: Color, share: f32) -> Color {
    colour.with_a((share.clamp(0.0, 1.0) * 255.0) as u8)
}

impl Pattern {
    fn draw(&self, canvas: &Canvas, kind: &str, w: f32, h: f32) {
        match kind {
            "grooves" => self.grooves(canvas, w, h),
            "wave" => self.wave(canvas, w, h),
            "shapes" => self.shapes(canvas, w, h),
            _ => self.dots(canvas, w, h),
        }
    }

    fn line(colour: Color, width: f32) -> Paint {
        let mut paint = fill(colour);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_cap(skia_safe::PaintCap::Round);
        paint.set_stroke_width(width);
        paint
    }

    /// A record far larger than the card, its middle off one of its lower corners.
    fn grooves(&self, canvas: &Canvas, w: f32, h: f32) {
        let mut random = KotlinRandom::new(self.seed);
        let cx = if random.next_boolean() { w * 0.82 } else { w * 0.18 };
        let cy = h * (0.86 + random.next_float() * 0.1);
        let far = cx.max(w - cx).hypot(cy) * 1.05;
        let step = w / 70.0;
        let width = (w / 900.0).max(1.0);
        let mut r = w * 0.16;
        let mut at = 0;
        while r < far {
            // Every fourth a little brighter, as the grooves between songs catch the light.
            let line = Pattern::line(alpha(self.ink, if at % 4 == 0 { 0.19 } else { 0.11 }), width);
            canvas.draw_circle((cx, cy), r, &line);
            r += step;
            at += 1;
        }
        canvas.draw_circle((cx, cy), w * 0.13, &fill(alpha(self.ink, 0.12)));
        canvas.draw_circle((cx, cy), w * 0.012, &fill(alpha(self.deep, 0.35)));
        for turn in [-120.0f64, 60.0] {
            let a = turn.to_radians();
            let mut path = skia_safe::PathBuilder::new();
            path.move_to((cx, cy));
            path.line_to((cx + ((a - 0.06).cos() * f64::from(far)) as f32, cy + ((a - 0.06).sin() * f64::from(far)) as f32));
            path.line_to((cx + ((a + 0.06).cos() * f64::from(far)) as f32, cy + ((a + 0.06).sin() * f64::from(far)) as f32));
            path.close();
            canvas.draw_path(&path.snapshot(), &fill(alpha(self.ink, 0.035)));
        }
    }

    /// The period's listening as a sound wave: a bar to each stripe, mirrored about a line.
    fn wave(&self, canvas: &Canvas, w: f32, h: f32) {
        let heard = if self.values.is_empty() { vec![0.0; 60] } else { self.values.clone() };
        let most = heard.iter().copied().fold(f32::NAN, f32::max);
        let most = if most > 0.0 { most } else { 1.0 };
        let pitch = w / heard.len() as f32;
        let bar = (pitch * 0.42).max(1.5);
        let (middle, reach) = (h * 0.62, h * 0.3);
        for (at, &value) in heard.iter().enumerate() {
            // Never nothing, so that a quiet week is a tick and not a gap.
            let tall = reach * (0.04 + 0.96 * (value / most).sqrt());
            let x = pitch * (at as f32 + 0.5);
            canvas.draw_line((x, middle - tall), (x, middle + tall), &Pattern::line(alpha(self.ink, 0.1 + 0.12 * (value / most)), bar));
        }
    }

    /// Large shapes of the card's own colours, one of four ways of laying them out.
    fn shapes(&self, canvas: &Canvas, w: f32, h: f32) {
        let mut random = KotlinRandom::new(self.seed);
        let left = random.next_boolean();
        let x = |share: f32| if left { w * share } else { w * (1.0 - share) };
        let width = (w / 300.0).max(1.5);
        match self.seed.rem_euclid(4) {
            0 => {
                let (a, b, c) = (random.next_float(), random.next_float(), random.next_float());
                canvas.draw_circle((x(-0.1 + a * 0.15), h * (0.78 + b * 0.15)), w * (0.8 + c * 0.3), &fill(alpha(self.shade, 0.85)));
                let (a, b, c) = (random.next_float(), random.next_float(), random.next_float());
                canvas.draw_circle((x(0.85 + a * 0.2), h * (0.05 + b * 0.2)), w * (0.35 + c * 0.25), &fill(alpha(self.ink, 0.12)));
                let (a, b, c) = (random.next_float(), random.next_float(), random.next_float());
                canvas.draw_circle((x(0.2 + a * 0.2), h * (0.12 + b * 0.2)), w * (0.15 + c * 0.12), &Pattern::line(alpha(self.ink, 0.2), width));
            }
            1 => {
                canvas.save();
                let turn = (if left { -1.0 } else { 1.0 }) * (18.0 + random.next_float() * 22.0);
                canvas.rotate(turn, Some(Point::new(w / 2.0, h / 2.0)));
                let band = h * (0.1 + random.next_float() * 0.06);
                let mut y = -h * 0.2 + random.next_float() * band;
                let mut at = 0;
                while y < h * 1.2 {
                    let colour = if at % 3 == 1 { alpha(self.ink, 0.1) } else { alpha(self.shade, if at % 2 == 0 { 0.7 } else { 0.35 }) };
                    let tall = band * (0.5 + random.next_float() * 0.7);
                    canvas.draw_rect(Rect::from_ltrb(-w, y, w * 2.0, y + tall), &fill(colour));
                    y += band * 1.6;
                    at += 1;
                }
                canvas.restore();
            }
            2 => {
                let cx = x(-0.25 - random.next_float() * 0.2);
                let cy = h * (0.3 + random.next_float() * 0.4);
                let mut r = w * 0.3;
                let mut at = 0;
                while r < w * 1.8 {
                    let colour = if at % 3 == 0 { alpha(self.shade, 0.7) } else { alpha(self.ink, 0.09) };
                    let mut line = Pattern::line(colour, w * if at % 3 == 0 { 0.05 } else { 0.018 });
                    line.set_stroke_cap(skia_safe::PaintCap::Round);
                    canvas.draw_circle((cx, cy), r, &line);
                    r += w * (0.11 + random.next_float() * 0.05);
                    at += 1;
                }
            }
            _ => {
                let mut side = w * (0.62 + random.next_float() * 0.2);
                let mut y = h * (0.55 + random.next_float() * 0.2);
                let mut at = 0;
                while side > w * 0.12 && at < 5 {
                    canvas.save();
                    let sx = x(0.82 - at as f32 * 0.05);
                    let turn = (if left { 1.0 } else { -1.0 }) * (10.0 + at as f32 * 12.0 + random.next_float() * 8.0);
                    canvas.rotate(turn, Some(Point::new(sx, y)));
                    let colour = if at % 2 == 0 { alpha(self.shade, 0.65) } else { alpha(self.ink, 0.1) };
                    canvas.draw_rect(Rect::from_ltrb(sx - side / 2.0, y - side / 2.0, sx + side / 2.0, y + side / 2.0), &fill(colour));
                    canvas.restore();
                    y -= side * 0.42;
                    side *= 0.66;
                    at += 1;
                }
                let r = random.next_float();
                canvas.draw_circle((x(0.18), h * (0.82 + r * 0.1)), w * 0.2, &Pattern::line(alpha(self.ink, 0.18), width));
            }
        }
    }

    /// A halftone screen, its dots swelling across it as if lit from one corner.
    fn dots(&self, canvas: &Canvas, w: f32, h: f32) {
        let mut random = KotlinRandom::new(self.seed);
        let pitch = w / 34.0;
        let phase_x = random.next_float() * 6.0;
        let phase_y = random.next_float() * 6.0;
        let lx = if random.next_boolean() { 0.0 } else { w };
        let ly = if random.next_boolean() { 0.0 } else { h };
        let farthest = w.hypot(h);
        let paint = fill(alpha(self.ink, 0.15));
        let (mut row, mut y) = (0, pitch / 2.0);
        while y < h {
            // Every other row a half step along, as a printer's screen is set.
            let mut x = if row % 2 == 0 { pitch / 2.0 } else { pitch };
            while x < w {
                let near = 1.0 - (x - lx).hypot(y - ly) / farthest;
                let swell = 0.5 + 0.25 * (x / w * 5.0 + phase_x).sin() * (y / h * 4.0 + phase_y).cos();
                let r = pitch * 0.42 * (near * 0.8 + swell * 0.4).clamp(0.08, 1.0);
                canvas.draw_circle((x, y), r, &paint);
                x += pitch;
            }
            y += pitch * 0.87;
            row += 1;
        }
    }
}

/// A gradient [from] one colour [to] another over [rect], straight down between [places].
pub fn fade_down(canvas: &Canvas, rect: Rect, from: Color, to: Color, places: [f32; 2]) {
    let shader: Option<Shader> = super::paint::linear((Point::new(rect.left, rect.top), Point::new(rect.left, rect.bottom)), [from, to].as_slice(),
        Some(&places[..]));
    let mut paint = Paint::default();
    paint.set_shader(shader);
    canvas.draw_rect(rect, &paint);
}

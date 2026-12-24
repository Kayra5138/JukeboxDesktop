//! The picture of a kind of listener on the recap's card: the phone's EmblemView.kt, line for line,
//! in its frame of 270 by 220 points scaled to the room it is given: a crescent moon holding the
//! song of the nights among stars, the sun of the mornings over hills, a heart with the artist in
//! it, the song of a day inside the arrow of a repeat, a compass with the new artists round it,
//! covers hurrying past a skip, a record played round to its end, the year's covers in a ring.

use skia_safe::{
    Canvas, Color, Image, Matrix, Paint, PaintStyle, Path, PathEffect, PathOp, Point, Rect, Shader,
};

use super::paint::{blur_of, fill, round};
use super::random::KotlinRandom;
use super::text::{Align, Style, lay};

pub const FRAME_W: f32 = 270.0;
pub const FRAME_H: f32 = 220.0;
/// The radius the new artists go round the compass on.
const ORBIT: f32 = 96.0;

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r, g, b)
}
const STARLIGHT: (u8, u8, u8) = (255, 248, 220);
const MOON: (u8, u8, u8) = (243, 226, 166);
const MOON_LIGHT: (u8, u8, u8) = (255, 251, 232);
const MOON_DARK: (u8, u8, u8) = (212, 190, 120);
const SUN: (u8, u8, u8) = (255, 201, 90);
const SUN_LIGHT: (u8, u8, u8) = (255, 231, 160);
const SILHOUETTE: (u8, u8, u8) = (10, 14, 36);

fn c((r, g, b): (u8, u8, u8)) -> Color {
    rgb(r, g, b)
}

/// [colour] at [alpha] of full strength, as `Color.argb((alpha * 255).toInt(), …)`.
fn with_alpha(colour: Color, alpha: f32) -> Color {
    colour.with_a((alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// One emblem being drawn: the picture's state and the scale of its frame.
pub struct Emblem<'a> {
    pub kind: &'a str,
    /// The period's pictures in order, or none where one is not to be had.
    pub pictures: Vec<Option<&'a Image>>,
    pub share: f32,
    pub accent: Color,
    k: f32,
}

impl<'a> Emblem<'a> {
    pub fn new(kind: &'a str, pictures: Vec<Option<&'a Image>>, share: f32, accent: Color) -> Emblem<'a> {
        Emblem { kind, pictures, share: share.clamp(0.0, 1.0), accent, k: 1.0 }
    }

    fn u(&self, points: f32) -> f32 {
        points * self.k
    }

    /// Draws it in the box at [x], [y], [width] by [height], centred at the frame's own shape.
    pub fn draw(&mut self, canvas: &Canvas, x: f32, y: f32, width: f32, height: f32) {
        self.k = (width / FRAME_W).min(height / FRAME_H);
        canvas.save();
        canvas.translate((x + (width - self.u(FRAME_W)) / 2.0, y + (height - self.u(FRAME_H)) / 2.0));
        match self.kind {
            "night" => self.night(canvas),
            "early" => self.early(canvas),
            "devoted" => self.devoted(canvas),
            "repeat" => self.repeat(canvas),
            "explorer" => self.explorer(canvas),
            "restless" => self.restless(canvas),
            "whole" => self.whole(canvas),
            _ => self.all_rounder(canvas),
        }
        canvas.restore();
    }

    fn line(&self, colour: Color, width: f32) -> Paint {
        let mut paint = fill(colour);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(self.u(width));
        paint.set_stroke_cap(skia_safe::PaintCap::Round);
        paint.set_stroke_join(skia_safe::PaintJoin::Round);
        paint
    }

    fn circle(&self, cx: f32, cy: f32, r: f32) -> Path {
        round(self.u(cx), self.u(cy), self.u(r))
    }

    /// Picture [at] filling [bounds], cut to [clip]: from its middle, or with a face at [face]'s
    /// first share of its height put at its second share of the shape's; a soft fill while none.
    fn draw_picture(&self, canvas: &Canvas, at: usize, clip: &Path, bounds: Rect, face: Option<(f32, f32)>, alpha: u8) {
        canvas.save();
        canvas.clip_path(clip, None, true);
        match self.pictures.get(at).copied().flatten() {
            None => {
                canvas.draw_rect(bounds, &fill(Color::from_argb(40, 255, 255, 255)));
            }
            Some(image) => {
                let (iw, ih) = (image.width() as f32, image.height() as f32);
                let mut scale = (bounds.width() / iw).max(bounds.height() / ih);
                let mut top = bounds.center_y() - ih * scale / 2.0;
                if let Some((from, to)) = face {
                    scale = scale.max(bounds.height() * to / (ih * from)).max(bounds.height() * (1.0 - to) / (ih * (1.0 - from)));
                    top = bounds.top + bounds.height() * to - ih * scale * from;
                }
                let mut paint = Paint::default();
                paint.set_anti_alias(true);
                paint.set_alpha(alpha);
                let rect = Rect::from_xywh(bounds.center_x() - iw * scale / 2.0, top, iw * scale, ih * scale);
                canvas.draw_image_rect_with_sampling_options(
                    image,
                    None,
                    rect,
                    skia_safe::SamplingOptions::new(skia_safe::FilterMode::Linear, skia_safe::MipmapMode::Linear),
                    &paint,
                );
            }
        }
        canvas.restore();
    }

    fn round_picture(&self, canvas: &Canvas, at: usize, cx: f32, cy: f32, r: f32) {
        let bounds = Rect::from_ltrb(self.u(cx - r), self.u(cy - r), self.u(cx + r), self.u(cy + r));
        self.draw_picture(canvas, at, &self.circle(cx, cy, r), bounds, None, 255);
    }

    #[allow(clippy::too_many_arguments)]
    fn square_picture(&self, canvas: &Canvas, at: usize, cx: f32, cy: f32, side: f32, corner: f32, turn: f32, alpha: u8, shadow: bool) {
        canvas.save();
        canvas.rotate(turn, Some(Point::new(self.u(cx), self.u(cy))));
        let rect = Rect::from_ltrb(self.u(cx - side / 2.0), self.u(cy - side / 2.0), self.u(cx + side / 2.0), self.u(cy + side / 2.0));
        let shape = super::paint::rounded(rect, self.u(corner));
        if shadow {
            self.shadow_under(canvas, &shape, (f32::from(alpha) * 0.55) as u8);
        }
        self.draw_picture(canvas, at, &shape, rect, None, alpha);
        canvas.restore();
    }

    fn shadow_under(&self, canvas: &Canvas, shape: &Path, alpha: u8) {
        canvas.save();
        canvas.translate((0.0, self.u(6.0)));
        let mut paint = fill(Color::from_argb(alpha, 0, 0, 0));
        paint.set_mask_filter(blur_of(self.u(9.0)));
        canvas.draw_path(shape, &paint);
        canvas.restore();
    }

    fn glow(&self, canvas: &Canvas, cx: f32, cy: f32, r: f32, colour: Color, strength: f32) {
        let colours = [with_alpha(colour, strength), with_alpha(colour, strength * 0.35), with_alpha(colour, 0.0)];
        let shader = super::paint::radial(Point::new(self.u(cx), self.u(cy)), self.u(r), colours.as_slice(), Some(&[0.0, 0.55, 1.0][..]));
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_shader(shader);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(r), &paint);
    }

    /// A star of four points, lit round.
    fn sparkle(&self, canvas: &Canvas, cx: f32, cy: f32, r: f32, colour: Color, alpha: f32) {
        let (x, y, big) = (self.u(cx), self.u(cy), self.u(r));
        let small = big * 0.22;
        let mut p = skia_safe::PathBuilder::new();
        p.move_to((x, y - big));
        p.quad_to((x + small * 0.3, y - small * 0.3), (x + big, y));
        p.quad_to((x + small * 0.3, y + small * 0.3), (x, y + big));
        p.quad_to((x - small * 0.3, y + small * 0.3), (x - big, y));
        p.quad_to((x - small * 0.3, y - small * 0.3), (x, y - big));
        p.close();
        let mut soft = fill(with_alpha(colour, alpha * 0.6));
        soft.set_mask_filter(blur_of(big * 0.45));
        canvas.draw_path(&p.snapshot(), &soft);
        canvas.draw_path(&p.snapshot(), &fill(with_alpha(colour, alpha)));
    }

    fn night(&self, canvas: &Canvas) {
        // The sky's dust of stars, the same for every card.
        let mut random = KotlinRandom::new(7);
        for _ in 0..52 {
            let x = random.next_float() * 262.0 + 4.0;
            let y = random.next_float() * 170.0 + 2.0;
            let r = [0.5, 0.7, 0.9, 1.2][random.next_below(4) as usize];
            let a = 0.3 + random.next_float() * 0.6;
            canvas.draw_circle((self.u(x), self.u(y)), self.u(r), &fill(with_alpha(Color::WHITE, a)));
        }
        // Two of the stars joined, as a chart of the sky would.
        let chart = self.line(with_alpha(Color::WHITE, 0.26), 0.7);
        let mut one = skia_safe::PathBuilder::new();
        one.move_to((self.u(30.0), self.u(36.0)));
        one.line_to((self.u(62.0), self.u(58.0)));
        one.line_to((self.u(96.0), self.u(46.0)));
        one.line_to((self.u(122.0), self.u(16.0)));
        canvas.draw_path(&one.snapshot(), &chart);
        let mut two = skia_safe::PathBuilder::new();
        two.move_to((self.u(222.0), self.u(24.0)));
        two.line_to((self.u(240.0), self.u(66.0)));
        two.line_to((self.u(234.0), self.u(128.0)));
        canvas.draw_path(&two.snapshot(), &chart);
        self.sparkle(canvas, 30.0, 36.0, 8.0, c(STARLIGHT), 1.0);
        self.sparkle(canvas, 122.0, 16.0, 5.0, c(STARLIGHT), 0.85);
        self.sparkle(canvas, 222.0, 24.0, 7.0, c(STARLIGHT), 0.9);
        self.sparkle(canvas, 234.0, 128.0, 9.0, c(STARLIGHT), 1.0);
        self.sparkle(canvas, 24.0, 150.0, 5.5, c(STARLIGHT), 0.8);

        // The moon, a crescent of it, its hollow on the right where the song sits.
        self.glow(canvas, 128.0, 96.0, 104.0, c(MOON), 0.45);
        let moon = self.circle(118.0, 96.0, 72.0);
        let bite = self.circle(152.0, 84.0, 62.0);
        let crescent = moon.op(&bite, PathOp::Difference).unwrap_or(moon);
        let shader = super::paint::radial(
            Point::new(self.u(90.0), self.u(80.0)),
            self.u(90.0),
            [c(MOON_LIGHT), c(MOON), c(MOON_DARK)].as_slice(),
            Some(&[0.0, 0.6, 1.0][..])
        );
        let mut paint = fill(Color::WHITE);
        paint.set_shader(shader);
        canvas.draw_path(&crescent, &paint);
        // Its seas, faint, on the crescent only.
        canvas.save();
        canvas.clip_path(&crescent, None, true);
        let seas = fill(with_alpha(c(MOON_DARK), 0.55));
        for (x, y, r) in [(70.0, 78.0, 7.0), (64.0, 118.0, 10.0), (86.0, 146.0, 5.0), (98.0, 36.0, 4.0)] {
            canvas.draw_circle((self.u(x), self.u(y)), self.u(r), &seas);
        }
        canvas.restore();
        // The song of the nights in its hollow, ringed in moonlight.
        self.glow(canvas, 156.0, 86.0, 64.0, c(MOON), 0.35);
        self.round_picture(canvas, 0, 156.0, 86.0, 48.0);
        canvas.draw_circle((self.u(156.0), self.u(86.0)), self.u(48.0), &self.line(c(MOON), 3.0));

        // The hill at the foot and the owl on it.
        let mut hill = skia_safe::PathBuilder::new();
        hill.move_to((0.0, self.u(196.0)));
        hill.cubic_to((self.u(40.0), self.u(182.0)), (self.u(80.0), self.u(190.0)), (self.u(120.0), self.u(184.0)));
        hill.cubic_to((self.u(160.0), self.u(178.0)), (self.u(200.0), self.u(186.0)), (self.u(FRAME_W), self.u(180.0)));
        hill.line_to((self.u(FRAME_W), self.u(FRAME_H)));
        hill.line_to((0.0, self.u(FRAME_H)));
        hill.close();
        canvas.draw_path(&hill.snapshot(), &fill(c(SILHOUETTE)));
        self.owl(canvas, 212.0, 187.0);
    }

    /// An owl sitting at ([x], [y]), its feet there.
    fn owl(&self, canvas: &Canvas, x: f32, y: f32) {
        let body = fill(c(SILHOUETTE));
        canvas.draw_oval(Rect::from_ltrb(self.u(x - 10.0), self.u(y - 26.0), self.u(x + 10.0), self.u(y)), &body);
        let mut tail = skia_safe::PathBuilder::new();
        tail.move_to((self.u(x - 4.0), self.u(y - 2.0)));
        tail.line_to((self.u(x), self.u(y + 5.0)));
        tail.line_to((self.u(x + 4.0), self.u(y - 2.0)));
        tail.close();
        canvas.draw_path(&tail.snapshot(), &body);
        let toes = self.line(c(SILHOUETTE), 1.4);
        for side in [-1.0, 1.0] {
            let fx = x + side * 4.5;
            for toe in [-1.6, 0.0, 1.6] {
                canvas.draw_line((self.u(fx), self.u(y - 1.0)), (self.u(fx + toe), self.u(y + 2.5)), &toes);
            }
        }
        canvas.draw_circle((self.u(x), self.u(y - 26.0)), self.u(9.0), &body);
        let mut ears = skia_safe::PathBuilder::new();
        ears.move_to((self.u(x - 8.0), self.u(y - 30.0)));
        ears.line_to((self.u(x - 10.0), self.u(y - 39.0)));
        ears.line_to((self.u(x - 3.0), self.u(y - 33.0)));
        ears.close();
        ears.move_to((self.u(x + 8.0), self.u(y - 30.0)));
        ears.line_to((self.u(x + 10.0), self.u(y - 39.0)));
        ears.line_to((self.u(x + 3.0), self.u(y - 33.0)));
        ears.close();
        canvas.draw_path(&ears.snapshot(), &body);
        for side in [-3.6, 3.6] {
            canvas.draw_circle((self.u(x + side), self.u(y - 27.0)), self.u(2.3), &fill(c(MOON_LIGHT)));
            canvas.draw_circle((self.u(x + side), self.u(y - 27.0)), self.u(1.0), &body);
        }
    }

    fn early(&self, canvas: &Canvas) {
        canvas.save();
        canvas.clip_rect(Rect::from_wh(self.u(FRAME_W), self.u(FRAME_H)), None, true);
        self.glow(canvas, 135.0, 170.0, 150.0, c(SUN_LIGHT), 0.55);
        // The rays, longer and shorter by turns, fading out from the sun.
        for i in 0..15 {
            let turn = (f64::from(-84 + i * 12) - 90.0).to_radians();
            let near = 76.0;
            let far = if i % 2 == 0 { 124.0 } else { 106.0 };
            let x0 = 135.0 + (turn.cos() * near) as f32;
            let y0 = 132.0 + (turn.sin() * near) as f32;
            let x1 = 135.0 + (turn.cos() * far) as f32;
            let y1 = 132.0 + (turn.sin() * far) as f32;
            let shader = super::paint::linear(
                (Point::new(self.u(x0), self.u(y0)), Point::new(self.u(x1), self.u(y1))),
                [c(SUN), with_alpha(c(SUN), 0.0)].as_slice(),
                None
            );
            let mut ray = self.line(Color::WHITE, if i % 2 == 0 { 4.0 } else { 3.0 });
            ray.set_shader(shader);
            canvas.draw_line((self.u(x0), self.u(y0)), (self.u(x1), self.u(y1)), &ray);
        }
        // The sun: the song of the mornings, in a ring of light.
        self.glow(canvas, 135.0, 132.0, 82.0, c(SUN), 0.6);
        self.round_picture(canvas, 0, 135.0, 132.0, 58.0);
        canvas.draw_circle((self.u(135.0), self.u(132.0)), self.u(58.0), &self.line(c(SUN_LIGHT), 3.0));
        self.hills(canvas);
        // Birds going over.
        let birds = self.line(rgb(58, 26, 58), 1.6);
        for (bx, by, bw) in [(36.0, 40.0, 18.0), (60.0, 28.0, 12.0), (202.0, 50.0, 16.0), (224.0, 36.0, 10.0)] {
            let mut bird = skia_safe::PathBuilder::new();
            bird.move_to((self.u(bx), self.u(by + bw / 4.0)));
            bird.quad_to((self.u(bx + bw / 4.0), self.u(by)), (self.u(bx + bw / 2.0), self.u(by + bw / 4.0)));
            bird.quad_to((self.u(bx + 3.0 * bw / 4.0), self.u(by)), (self.u(bx + bw), self.u(by + bw / 4.0)));
            canvas.draw_path(&bird.snapshot(), &birds);
        }
        canvas.restore();
    }

    fn hills(&self, canvas: &Canvas) {
        let layers: [(f32, [Color; 2], [f32; 10]); 3] = [
            (150.0, [Color::from_argb(220, 194, 87, 122), Color::from_argb(220, 160, 70, 110)], [40.0, 20.0, 80.0, 36.0, 120.0, 28.0, 170.0, 18.0, 210.0, 36.0]),
            (166.0, [rgb(122, 47, 94), rgb(100, 38, 80)], [50.0, 30.0, 100.0, 48.0, 150.0, 38.0, 200.0, 28.0, 230.0, 42.0]),
            (182.0, [rgb(62, 26, 64), rgb(46, 20, 50)], [60.0, 52.0, 120.0, 66.0, 180.0, 56.0, 220.0, 50.0, 250.0, 58.0]),
        ];
        for (top, colours, wave) in layers {
            let mut p = skia_safe::PathBuilder::new();
            p.move_to((0.0, self.u(top)));
            p.cubic_to((self.u(wave[0]), self.u(top - 14.0)), (self.u(wave[2]), self.u(top + 8.0)), (self.u(135.0), self.u(top - 2.0)));
            p.cubic_to((self.u(190.0), self.u(top - 12.0)), (self.u(wave[8]), self.u(top + 6.0)), (self.u(FRAME_W), self.u(top - 6.0)));
            p.line_to((self.u(FRAME_W), self.u(FRAME_H)));
            p.line_to((0.0, self.u(FRAME_H)));
            p.close();
            let shader = super::paint::linear((Point::new(0.0, self.u(top - 14.0)), Point::new(0.0, self.u(FRAME_H))), colours.as_slice(),
                None);
            let mut paint = fill(Color::WHITE);
            paint.set_shader(shader);
            canvas.draw_path(&p.snapshot(), &paint);
        }
    }

    /// A heart [w] wide whose top middle is at ([cx], [top]).
    fn heart(&self, cx: f32, top: f32, w: f32) -> Path {
        let h = w * 0.92;
        let mut p = skia_safe::PathBuilder::new();
        p.move_to((self.u(cx), self.u(top + h * 0.26)));
        p.cubic_to((self.u(cx), self.u(top + h * 0.02)), (self.u(cx - w * 0.5), self.u(top - h * 0.06)), (self.u(cx - w * 0.5), self.u(top + h * 0.3)));
        p.cubic_to((self.u(cx - w * 0.5), self.u(top + h * 0.6)), (self.u(cx - w * 0.18), self.u(top + h * 0.78)), (self.u(cx), self.u(top + h)));
        p.cubic_to((self.u(cx + w * 0.18), self.u(top + h * 0.78)), (self.u(cx + w * 0.5), self.u(top + h * 0.6)), (self.u(cx + w * 0.5), self.u(top + h * 0.3)));
        p.cubic_to((self.u(cx + w * 0.5), self.u(top - h * 0.06)), (self.u(cx), self.u(top + h * 0.02)), (self.u(cx), self.u(top + h * 0.26)));
        p.close();
        p.detach()
    }

    fn devoted(&self, canvas: &Canvas) {
        for (x, y, w, a) in [(36.0, 40.0, 16.0, 0.7), (230.0, 62.0, 12.0, 0.6), (222.0, 170.0, 18.0, 0.7), (48.0, 164.0, 10.0, 0.5)] {
            canvas.draw_path(&self.heart(x, y, w), &fill(with_alpha(rgb(255, 143, 168), a)));
        }
        let outer = self.heart(135.0, 14.0, 184.0);
        self.shadow_under(canvas, &outer, 150);
        let shader = super::paint::linear(
            (Point::new(self.u(70.0), self.u(14.0)), Point::new(self.u(200.0), self.u(190.0))),
            [rgb(255, 122, 152), rgb(224, 48, 90), rgb(160, 24, 66)].as_slice(),
            Some(&[0.0, 0.6, 1.0][..])
        );
        let mut paint = fill(Color::WHITE);
        paint.set_shader(shader);
        canvas.draw_path(&outer, &paint);
        // The artist inside, cut to the heart, a face put below its dip, and a gloss.
        let inner = self.heart(135.0, 26.0, 158.0);
        let bounds = Rect::from_ltrb(self.u(135.0 - 79.0), self.u(26.0), self.u(135.0 + 79.0), self.u(26.0 + 158.0 * 0.92));
        self.draw_picture(canvas, 0, &inner, bounds, Some((0.3, 0.44)), 255);
        canvas.save();
        canvas.clip_path(&inner, None, true);
        self.glow(canvas, 96.0, 58.0, 52.0, Color::WHITE, 0.32);
        canvas.restore();
        self.sparkle(canvas, 226.0, 28.0, 8.0, rgb(255, 208, 220), 1.0);
        self.sparkle(canvas, 34.0, 116.0, 6.0, rgb(255, 208, 220), 0.9);
    }

    fn repeat(&self, canvas: &Canvas) {
        let (cx, cy) = (135.0, 105.0);
        // The track a song goes round on, dashed, and the arrow going round on it.
        let mut track = self.line(with_alpha(self.accent, 0.35), 1.0);
        track.set_path_effect(PathEffect::dash(&[self.u(4.0), self.u(4.0)], 0.0));
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(104.0), &track);
        let (r, start, sweep) = (86.0f32, -50.0f32, 290.0f32);
        let shader: Option<Shader> = super::paint::sweep(
            Point::new(self.u(cx), self.u(cy)),
            [with_alpha(self.accent, 0.15), self.accent, self.accent].as_slice(),
            Some(&[0.0, 0.25, 1.0][..]), Some(&Matrix::rotate_deg_pivot(start, Point::new(self.u(cx), self.u(cy)))),
        );
        let mut arrow = self.line(Color::WHITE, 13.0);
        arrow.set_shader(shader);
        canvas.draw_arc(Rect::from_ltrb(self.u(cx - r), self.u(cy - r), self.u(cx + r), self.u(cy + r)), start, sweep, false, &arrow);
        // Its head, pointing on round.
        let end = f64::from(start + sweep).to_radians();
        let ex = cx + (end.cos() * f64::from(r)) as f32;
        let ey = cy + (end.sin() * f64::from(r)) as f32;
        let along = end + std::f64::consts::FRAC_PI_2;
        let (ax, ay) = (along.cos() as f32, along.sin() as f32);
        let (outx, outy) = (end.cos() as f32, end.sin() as f32);
        let mut head = skia_safe::PathBuilder::new();
        head.move_to((self.u(ex + ax * 16.0), self.u(ey + ay * 16.0)));
        head.line_to((self.u(ex - ax * 4.0 + outx * 15.0), self.u(ey - ay * 4.0 + outy * 15.0)));
        head.line_to((self.u(ex - ax * 4.0 - outx * 15.0), self.u(ey - ay * 4.0 - outy * 15.0)));
        head.close();
        canvas.draw_path(&head.snapshot(), &fill(self.accent));
        // The song of the day in the middle, turned a little.
        self.square_picture(canvas, 0, cx, cy, 104.0, 14.0, -4.0, 255, true);
    }

    fn explorer(&self, canvas: &Canvas) {
        let (cx, cy) = (135.0f32, 105.0f32);
        let mut orbit = self.line(with_alpha(self.accent, 0.4), 1.5);
        orbit.set_path_effect(PathEffect::dash(&[self.u(5.0), self.u(5.0)], 0.0));
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(ORBIT), &orbit);
        // The compass: its face, its rim and the inner rim.
        self.shadow_under(canvas, &self.circle(cx, cy, 72.0), 120);
        let shader =
            super::paint::radial(Point::new(self.u(cx), self.u(cy)), self.u(72.0), [rgb(29, 58, 94), rgb(15, 36, 64)].as_slice(), None);
        let mut face = fill(Color::WHITE);
        face.set_shader(shader);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(72.0), &face);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(72.0), &self.line(self.accent, 3.0));
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(65.0), &self.line(with_alpha(self.accent, 0.35), 1.0));
        // Its marks, larger at the quarters and the four between.
        for a in (0..360).step_by(15) {
            let turn = (f64::from(a) - 90.0).to_radians();
            let long = a % 45 == 0;
            let r0 = if long { 54.0 } else { 59.0 };
            let mark = self.line(self.accent, if long { 2.5 } else { 1.5 });
            canvas.draw_line(
                (self.u(cx + (turn.cos() * r0) as f32), self.u(cy + (turn.sin() * r0) as f32)),
                (self.u(cx + (turn.cos() * 64.0) as f32), self.u(cy + (turn.sin() * 64.0) as f32)),
                &mark,
            );
        }
        // The rose behind the needle, faint.
        let mut rose = skia_safe::PathBuilder::new();
        for i in 0..8 {
            let a = (f64::from(i) * 45.0 - 90.0).to_radians();
            let far = if i % 2 == 0 { 44.0 } else { 29.0 };
            let side = (f64::from(i) * 45.0 - 90.0 + 22.5).to_radians();
            let (x, y) = (cx + (a.cos() * far) as f32, cy + (a.sin() * far) as f32);
            let (sx, sy) = (cx + (side.cos() * 8.0) as f32, cy + (side.sin() * 8.0) as f32);
            if i == 0 {
                rose.move_to((self.u(x), self.u(y)));
            } else {
                rose.line_to((self.u(x), self.u(y)));
            }
            rose.line_to((self.u(sx), self.u(sy)));
        }
        rose.close();
        canvas.draw_path(&rose.snapshot(), &fill(with_alpha(rgb(207, 230, 255), 0.22)));
        // The needle: north red, south pale.
        let needle = |tip: f32| {
            let mut p = skia_safe::PathBuilder::new();
            p.move_to((self.u(cx), self.u(cy + tip)));
            p.line_to((self.u(cx + 7.0), self.u(cy)));
            p.line_to((self.u(cx - 7.0), self.u(cy)));
            p.close();
            p.detach()
        };
        canvas.draw_path(&needle(-53.0), &fill(rgb(255, 106, 106)));
        canvas.draw_path(&needle(53.0), &fill(rgb(240, 244, 255)));
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(6.0), &fill(self.accent));
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(2.5), &fill(rgb(15, 36, 64)));
        // North, said, bold, centred on its line as Paint.Align.CENTER sets it.
        let accent = [self.accent.r(), self.accent.g(), self.accent.b(), self.accent.a()];
        let north = lay("N", &Style { align: Align::Start, ..Style::new(self.u(11.0), 700.0, accent) }, None);
        north.draw(canvas, self.u(cx) - north.widest / 2.0, self.u(cy - 42.0) - north.first_baseline);
        // The new artists on the orbit, each wholly inside the frame.
        for (i, (angle, r, at)) in [(50.0f64, 30.0f32, 0usize), (235.0, 27.0, 1), (130.0, 24.0, 2)].into_iter().enumerate() {
            if i >= self.pictures.len() {
                break;
            }
            let turn = (angle - 90.0).to_radians();
            let x = cx + (turn.cos() * f64::from(ORBIT)) as f32;
            let y = cy + (turn.sin() * f64::from(ORBIT)) as f32;
            self.shadow_under(canvas, &self.circle(x, y, r), 110);
            self.round_picture(canvas, at, x, y, r);
            canvas.draw_circle((self.u(x), self.u(y)), self.u(r), &self.line(self.accent, 3.0));
        }
    }

    fn restless(&self, canvas: &Canvas) {
        // The lines it goes by on.
        for (x, y, w) in [(4.0, 76.0, 64.0), (12.0, 104.0, 86.0), (0.0, 132.0, 74.0), (18.0, 160.0, 54.0), (30.0, 186.0, 40.0)] {
            let shader = super::paint::linear((Point::new(self.u(x), 0.0), Point::new(self.u(x + w), 0.0)), [with_alpha(self.accent, 0.0), with_alpha(self.accent, 0.65)].as_slice(),
                None);
            let mut line = self.line(Color::WHITE, 2.0);
            line.set_shader(shader);
            canvas.draw_line((self.u(x), self.u(y)), (self.u(x + w), self.u(y)), &line);
        }
        // The covers going by, each nearer and larger and clearer than the last.
        let sizes = [56.0, 70.0, 86.0, 104.0];
        let xs = [58.0, 98.0, 146.0, 202.0];
        for i in 0..sizes.len() {
            if i >= self.pictures.len() {
                continue;
            }
            let alpha = (90 + i * 55).min(255) as u8;
            self.square_picture(canvas, i, xs[i], 112.0, sizes[i], 8.0 + i as f32, -12.0 + i as f32 * 5.0, alpha, i == sizes.len() - 1);
        }
        // The skip, lit.
        self.glow(canvas, 224.0, 188.0, 36.0, self.accent, 0.5);
        canvas.draw_circle((self.u(224.0), self.u(188.0)), self.u(24.0), &fill(self.accent));
        let dark = fill(rgb(42, 26, 10));
        let mut skip = skia_safe::PathBuilder::new();
        for start in [212.0, 223.0] {
            skip.move_to((self.u(start), self.u(178.0)));
            skip.line_to((self.u(start + 12.0), self.u(188.0)));
            skip.line_to((self.u(start), self.u(198.0)));
            skip.close();
        }
        canvas.draw_path(&skip.snapshot(), &dark);
        canvas.draw_rect(Rect::from_ltrb(self.u(235.5), self.u(178.0), self.u(238.5), self.u(198.0)), &dark);
    }

    fn whole(&self, canvas: &Canvas) {
        let (cx, cy) = (126.0f32, 108.0f32);
        // The ring round it, as far as the songs went through to their end.
        let ring = self.line(with_alpha(self.accent, 0.22), 7.0);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(100.0), &ring);
        let done = self.line(self.accent, 7.0);
        canvas.draw_arc(Rect::from_ltrb(self.u(cx - 100.0), self.u(cy - 100.0), self.u(cx + 100.0), self.u(cy + 100.0)), -90.0, 360.0 * self.share, false, &done);
        // The record, its grooves catching the light at two places.
        self.shadow_under(canvas, &self.circle(cx, cy, 90.0), 170);
        let shader =
            super::paint::radial(Point::new(self.u(cx), self.u(cy)), self.u(90.0), [rgb(32, 32, 32), rgb(10, 10, 10)].as_slice(), None);
        let mut disc = fill(Color::WHITE);
        disc.set_shader(shader);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(90.0), &disc);
        let mut r = 40.0f32;
        while r <= 86.0 {
            let groove = self.line(with_alpha(Color::WHITE, if (r as i32) % 8 == 0 { 0.1 } else { 0.055 }), 0.6);
            canvas.draw_circle((self.u(cx), self.u(cy)), self.u(r), &groove);
            r += 3.0;
        }
        let light = [
            Color::TRANSPARENT,
            with_alpha(Color::WHITE, 0.12),
            Color::TRANSPARENT,
            Color::TRANSPARENT,
            with_alpha(Color::WHITE, 0.08),
            Color::TRANSPARENT,
            Color::TRANSPARENT,
        ];
        let shader = super::paint::sweep(
            Point::new(self.u(cx), self.u(cy)),
            light.as_slice(),
            Some(&[0.0, 0.08, 0.16, 0.5, 0.58, 0.66, 1.0][..]), None
        );
        let mut shine = fill(Color::WHITE);
        shine.set_shader(shader);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(90.0), &shine);
        // Its label, the song heard longest, and the hole through it.
        self.round_picture(canvas, 0, cx, cy, 33.0);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(4.0), &fill(rgb(10, 10, 10)));
        // The arm, come in to the last groove.
        canvas.draw_circle((self.u(236.0), self.u(14.0)), self.u(11.0), &fill(rgb(140, 140, 140)));
        canvas.draw_circle((self.u(236.0), self.u(14.0)), self.u(6.0), &fill(rgb(200, 200, 200)));
        let shader = super::paint::linear(
            (Point::new(self.u(236.0), self.u(14.0)), Point::new(self.u(176.0), self.u(160.0))),
            [rgb(220, 220, 220), rgb(130, 130, 130)].as_slice(),
            None
        );
        let mut arm = self.line(Color::WHITE, 5.0);
        arm.set_shader(shader);
        canvas.draw_line((self.u(236.0), self.u(14.0)), (self.u(180.0), self.u(150.0)), &arm);
        canvas.save();
        canvas.rotate(22.0, Some(Point::new(self.u(178.0), self.u(156.0))));
        canvas.draw_round_rect(Rect::from_ltrb(self.u(170.0), self.u(146.0), self.u(188.0), self.u(170.0)), self.u(3.0), self.u(3.0), &fill(rgb(150, 150, 150)));
        canvas.restore();
    }

    fn all_rounder(&self, canvas: &Canvas) {
        let (cx, cy) = (135.0f32, 105.0f32);
        // A ring of every colour round the year's covers.
        let colours = [rgb(255, 106, 106), rgb(255, 207, 74), rgb(184, 245, 160), rgb(154, 208, 255), rgb(229, 184, 255), rgb(255, 106, 106)];
        let shader = super::paint::sweep(Point::new(self.u(cx), self.u(cy)), colours.as_slice(), None, None);
        let mut ring = self.line(Color::WHITE, 4.0);
        ring.set_shader(shader);
        canvas.draw_circle((self.u(cx), self.u(cy)), self.u(104.0), &ring);
        for i in 0..9usize.min(self.pictures.len()) {
            let x = cx + ((i % 3) as f32 - 1.0) * 56.0;
            let y = cy + ((i / 3) as f32 - 1.0) * 56.0;
            if i % 2 == 0 {
                self.shadow_under(canvas, &self.circle(x, y, 25.0), 120);
                self.round_picture(canvas, i, x, y, 25.0);
            } else {
                self.square_picture(canvas, i, x, y, 50.0, 9.0, 0.0, 255, true);
            }
        }
    }
}

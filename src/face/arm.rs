//! The arm over a record and the tape on a cassette's reels: where the needle stands and how far a
//! reel is wound (the phone's ui/coverFace.ts `armTurn` and `woundTo`), and the arm drawn as the
//! phone draws it (spectrum/TonearmView.kt: a round plinth with its bearing, a counterweight
//! behind it, a thin tube, and at the end the headshell turned in toward the middle with the
//! cartridge under it and a lift to the side), with Skia, which Android's Canvas is. Its measures
//! within the drawing are TonearmView's own, as shares of the record across; its colours and how
//! far the headshell is turned in come from the phone's file (data/face.json).

use skia_safe::{Canvas, Color, Paint, PaintStyle, Point, RRect, Rect, Shader};

use crate::recap::draw::paint::{linear, radial};

use super::data;

/// How far round a cassette's reel is wound, between its hub at nought and as far as the window
/// lets it be seen at one, with [share] of the tape on it: the tape on a reel is a ring, so its
/// edge goes out as the root of how much there is (woundTo).
pub fn wound_to(share: f64, hub: f64) -> f64 {
    let kept = if share.is_finite() { share.clamp(0., 1.) } else { 0. };
    (hub * hub + (1. - hub * hub) * kept).sqrt()
}

/// How far the arm is turned from hanging straight down, in degrees, for the needle to stand
/// [from] the middle of a record [size] across: worked out by halving, as the needle's distance
/// from the middle only falls as the arm turns in over the record (armTurn).
pub fn arm_turn(from: f64, size: f64) -> f64 {
    let d = data();
    let (pivot_x, pivot_y) = (size * d.pivot[0], size * d.pivot[1]);
    let arm = size * d.arm;
    let (mut low, mut high) = (0., 80.);
    for _ in 0..24 {
        let middle = (low + high) / 2.;
        let turn = middle * std::f64::consts::PI / 180.;
        let x = pivot_x - turn.sin() * arm - size / 2.;
        let y = pivot_y + turn.cos() * arm - size / 2.;
        if x.hypot(y) > from {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.
}

/// The arm's turn with [played] of the song gone (nought to one): its needle at the first groove
/// as the song starts and at the last as it ends (the phone's Tonearm).
pub fn turn_at(played: f64) -> f64 {
    let [first, last] = data().grooves;
    let played = if played.is_finite() { played.clamp(0., 1.) } else { 0. };
    arm_turn(first - (first - last) * played, 1.)
}

/// The arm turned [turn] degrees, over a record [side] pixels across: RGBA, its alpha
/// premultiplied, as Slint takes it.
pub fn picture(side: u32, turn: f32) -> Option<Vec<u8>> {
    let mut surface = skia_safe::surfaces::raster_n32_premul((side as i32, side as i32))?;
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas(), side as f32, turn);
    let info = skia_safe::ImageInfo::new((side as i32, side as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Premul, None);
    let mut pixels = vec![0u8; (side * side * 4) as usize];
    surface.read_pixels(&info, &mut pixels, (side * 4) as usize, (0, 0)).then_some(pixels)
}

/// The phone's colours as Skia's.
struct Colours {
    body: Color,
    shine: Color,
    cartridge: Color,
    rim: Color,
}

fn colour(hex: &str) -> Color {
    let [r, g, b, a] = crate::colour::rgba(hex);
    Color::from_argb(a, r, g, b)
}

/// TonearmView.onDraw, step for step.
fn draw(canvas: &Canvas, size: f32, turn: f32) {
    let d = data();
    let view = &d.tonearm_view;
    let c = Colours { body: colour(&view.body), shine: colour(&view.shine), cartridge: colour(&view.cartridge), rim: colour(&view.rim) };
    let offset = view.offset as f32;
    let (pivot_x, pivot_y) = (size * d.pivot[0] as f32, size * d.pivot[1] as f32);
    let angle = turn.to_radians();
    // Along the arm, from the pivot toward the needle, and across it.
    let (along_x, along_y) = (-angle.sin(), angle.cos());
    let mut rim = Paint::default();
    rim.set_anti_alias(true);
    rim.set_style(PaintStyle::Stroke);
    rim.set_color(c.rim);
    rim.set_stroke_width(size * 0.004);
    let mut fill = Paint::default();
    fill.set_anti_alias(true);

    let reach = size * d.arm as f32;
    let shell = size * 0.12;
    let (tip_x, tip_y) = (pivot_x + along_x * reach, pivot_y + along_y * reach);
    // Where the headshell meets the tube: back from the needle along the shell, which is turned in.
    let shell_angle = (turn + offset).to_radians();
    let joint_x = tip_x + shell_angle.sin() * shell * 0.9;
    let joint_y = tip_y - shell_angle.cos() * shell * 0.9;
    // The tube, straight from the pivot to there, and the counterweight behind the pivot on its line.
    let tube_turn = (-(joint_x - pivot_x)).atan2(joint_y - pivot_y).to_degrees();
    let tube_long = (joint_x - pivot_x).hypot(joint_y - pivot_y);
    canvas.save();
    canvas.translate((pivot_x, pivot_y));
    canvas.rotate(tube_turn, None);
    tube(canvas, &c, &mut fill, &rim, -size * 0.2, -size * 0.045, size * 0.075, size * 0.004);
    tube(canvas, &c, &mut fill, &rim, 0., tube_long + size * 0.01, size * 0.02, size * 0.01);
    canvas.restore();

    // The headshell, turned in from the tube, its far end on the groove.
    canvas.save();
    canvas.translate((tip_x, tip_y));
    canvas.rotate(turn + offset, None);
    // The lift, out to the side for a finger.
    let lift = Rect::new(-size * 0.055, -shell * 0.62, size * 0.004, -shell * 0.55);
    fill.set_shader(None);
    fill.set_color(c.body);
    round_rect(canvas, lift, size * 0.004, &fill, &rim);
    // The shell.
    let head = Rect::new(-size * 0.028, -shell, size * 0.028, 0.);
    fill.set_shader(across(head.left, head.right, &c, 0.45));
    round_rect(canvas, head, size * 0.008, &fill, &rim);
    // The cartridge under it, at the needle's end.
    let cartridge = Rect::new(-size * 0.02, -shell * 0.5, size * 0.02, size * 0.004);
    fill.set_shader(None);
    fill.set_color(c.cartridge);
    round_rect(canvas, cartridge, size * 0.004, &fill, &rim);
    canvas.restore();

    // The plinth and its bearing, over the end of the tube.
    let plinth = size * 0.075;
    fill.set_shader(radial(Point::new(pivot_x - plinth * 0.3, pivot_y - plinth * 0.3), plinth * 1.3, &[c.shine, c.body], None));
    canvas.draw_circle((pivot_x, pivot_y), plinth, &fill);
    canvas.draw_circle((pivot_x, pivot_y), plinth, &rim);
    fill.set_shader(None);
    fill.set_color(c.cartridge);
    canvas.draw_circle((pivot_x, pivot_y), plinth * 0.45, &fill);
    canvas.draw_circle((pivot_x, pivot_y), plinth * 0.45, &rim);
}

/// Lit down its middle from [left] to [right], the light at [shine] across, as a tube is.
fn across(left: f32, right: f32, c: &Colours, shine: f32) -> Option<Shader> {
    linear((Point::new(left, 0.), Point::new(right, 0.)), &[c.body, c.shine, c.body], Some(&[0., shine, 1.]))
}

fn round_rect(canvas: &Canvas, rect: Rect, round: f32, fill: &Paint, rim: &Paint) {
    let shape = RRect::new_rect_xy(rect, round, round);
    canvas.draw_rrect(shape, fill);
    canvas.draw_rrect(shape, rim);
}

/// A length of round tube along the arm, from [from] to [to] along it, [wide] across, with
/// rounded ends of [round]: lit down its middle, as a tube is.
#[allow(clippy::too_many_arguments)]
fn tube(canvas: &Canvas, c: &Colours, fill: &mut Paint, rim: &Paint, from: f32, to: f32, wide: f32, round: f32) {
    let rect = Rect::new(-wide / 2., from, wide / 2., to);
    fill.set_shader(across(-wide / 2., wide / 2., c, 0.4));
    round_rect(canvas, rect, round, fill, rim);
}

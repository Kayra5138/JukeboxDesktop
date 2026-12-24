//! The golden spiral over the recap's golden rectangle: the phone's SpiralView.kt, as one line
//! through the squares cut from the rectangle's top, right, foot and left, each quarter turning
//! about the corner the next square is cut beside; a glow out of focus, the gold, a light line
//! along its middle.

use skia_safe::{Canvas, Color, Path, Rect};

use super::paint::{blur_of, stroke};

/// The spiral through the rectangle at [left], [top], [w0] by [h0], for [turns] quarters.
fn spiral(left: f32, top: f32, w0: f32, h0: f32, turns: usize) -> Path {
    let mut path = skia_safe::PathBuilder::new();
    let (mut x, mut y, mut w, mut h) = (left, top, w0, h0);
    for at in 0..turns {
        let (side, cx, cy, start) = match at % 4 {
            0 => {
                let side = w;
                let out = (side, x, y + side, 270.0);
                y += side;
                h -= side;
                out
            }
            1 => {
                let side = h;
                let out = (side, x + w - side, y, 0.0);
                w -= side;
                out
            }
            2 => {
                let side = w;
                let out = (side, x + side, y + h - side, 90.0);
                h -= side;
                out
            }
            _ => {
                let side = h;
                let out = (side, x + side, y + side, 180.0);
                x += side;
                w -= side;
                out
            }
        };
        if side < 0.5 {
            break;
        }
        path.arc_to(Rect::from_ltrb(cx - side, cy - side, cx + side, cy + side), start, 90.0, at == 0);
    }
    path.detach()
}

/// Draws the spiral in a view [width] by [height], the rectangle [inset] inside it, [line] wide.
#[allow(clippy::too_many_arguments)]
pub fn draw(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, turns: usize, inset: f32, line: f32, gold: Color, glow: Color, light: Color) {
    let (frame_w, frame_h) = (width - inset * 2.0, height - inset * 2.0);
    if frame_w <= 0.0 || frame_h <= 0.0 {
        return;
    }
    let path = spiral(x + inset, y + inset, frame_w, frame_h, turns);
    let mut paint = stroke(glow, line * 3.2);
    paint.set_mask_filter(blur_of(line * 2.2));
    canvas.draw_path(&path, &paint);
    canvas.draw_path(&path, &stroke(gold, line));
    canvas.draw_path(&path, &stroke(light, line * 0.34));
}

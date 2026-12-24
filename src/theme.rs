//! The colours of the themes as the Android app writes them. The themes themselves, read from
//! theme/themes.json and put into the window, are the window's (crates/app, theme.rs).

use slint::Color;

/// `#rrggbb` or `#rrggbbaa`, as the Android app writes every colour.
pub fn parse(hex: &str) -> Color {
    let hex = hex.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(0);
    let alpha = if hex.len() >= 8 { byte(6) } else { 255 };
    Color::from_argb_u8(alpha, byte(0), byte(2), byte(4))
}

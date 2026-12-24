//! A window lit warm (the phone's warmth.ts, Effects.warmth: Sepia at 3000K): what each of red,
//! green and blue is multiplied by for the screen to look lit at a colour temperature, the whole
//! window under it (`i_slint_core::window_gains`, patches/slint-warm-window.patch). Held to the
//! phone's own numbers (data/warmth.json).

/// How white light of a colour temperature lights each of red, green and blue, as a share of
/// daylight's (6500K): the black body's colour, as Redshift's table has it, every five hundred
/// degrees (WHITES).
const WHITES: [(f32, [f32; 3]); 10] = [
    (2000., [1., 0.5436, 0.0868]),
    (2500., [1., 0.6437, 0.2882]),
    (3000., [1., 0.7198, 0.4286]),
    (3500., [1., 0.7799, 0.5464]),
    (4000., [1., 0.8285, 0.6482]),
    (4500., [1., 0.8686, 0.7369]),
    (5000., [1., 0.902, 0.8147]),
    (5500., [1., 0.9302, 0.8829]),
    (6000., [1., 0.9543, 0.9446]),
    (6500., [1., 1., 1.]),
];

/// What each of red, green and blue is multiplied by, as they are written (sRGB), for the window
/// to look lit at [kelvin]: the light's share between the table's two nearest, taken back through
/// the screen's curve (warmthGains).
pub fn gains(kelvin: f32) -> [f32; 3] {
    let at = kelvin.clamp(2000., 6500.);
    let upper = WHITES.iter().position(|&(k, _)| k >= at).unwrap_or(WHITES.len() - 1);
    let (k1, high) = WHITES[upper];
    let (k0, low) = WHITES[upper.saturating_sub(1)];
    let share = if k1 == k0 { 0. } else { (at - k0) / (k1 - k0) };
    [0, 1, 2].map(|i| (low[i] + (high[i] - low[i]) * share).powf(1. / 2.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own gains at a few temperatures, Sepia's among them (scripts/export-phone.mjs).
    #[test]
    fn lights_as_the_phone_does() {
        let phone: serde_json::Value = serde_json::from_str(include_str!("../data/warmth.json")).unwrap();
        for at in phone["gains"].as_array().unwrap() {
            let kelvin = at["kelvin"].as_f64().unwrap() as f32;
            let theirs: Vec<f32> = at["gains"].as_array().unwrap().iter().map(|g| g.as_f64().unwrap() as f32).collect();
            let ours = gains(kelvin);
            for i in 0..3 {
                assert!((ours[i] - theirs[i]).abs() < 1e-5, "{kelvin}K: {ours:?}, the phone {theirs:?}");
            }
        }
    }

    /// What the window's filter costs a frame at the most, drawn by Skia on the processor over a
    /// window 2560 by 1440 (the window's own frames are drawn on the graphics chip, where the one
    /// fill is cheaper still): `cargo test --release -p jukebox-logic -- --ignored
    /// warm_window_cost --nocapture`.
    #[test]
    #[ignore = "measures; run in release"]
    fn warm_window_cost() {
        let mut surface = skia_safe::surfaces::raster_n32_premul((2560, 1440)).unwrap();
        surface.canvas().clear(skia_safe::Color::from_rgb(241, 230, 210));
        let [r, g, b] = gains(3000.);
        let mut paint = skia_safe::Paint::new(skia_safe::Color4f { r, g, b, a: 1. }, None);
        paint.set_blend_mode(skia_safe::BlendMode::Modulate);
        let at = std::time::Instant::now();
        for _ in 0..100 {
            surface.canvas().draw_paint(&paint);
        }
        // Read back, so that what was asked is done before the clock is read.
        let _ = surface.image_snapshot();
        println!("the warm window's fill: {:.2} ms a frame (processor, 2560×1440)", at.elapsed().as_secs_f64() * 10.);
    }

    #[test]
    fn leaves_daylight_as_it_is_and_takes_more_blue_than_green_out() {
        assert_eq!(gains(6500.), [1., 1., 1.]);
        let [r, g, b] = gains(3000.);
        assert_eq!(r, 1.);
        assert!(b < g && g < 1.);
        assert!(gains(2000.)[2] < b);
    }
}

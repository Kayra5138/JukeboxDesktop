//! A song's sound drawn with its ends on it (the phone's TrimWaveView.kt): the whole of it, or
//! only what lies about one place. The bars belong to the song and not to the view, so that each
//! is the same sound wherever the view has moved to, and none flickers as it moves.

use std::fmt::Write;

/// From the middle of one bar to the next, and how far short of the top and foot they stay.
const APART: f64 = 3.5;
const SHORT: f64 = 6.;
/// The least of a bar, as a share of the tallest: silence is a row of dots.
const LEAST: f64 = 0.03;
/// How many peaks there are in a second of the song (`Shape`'s hundredths).
const PEAK_MS: f64 = 10.;

/// What of the song is seen, in ms: from [first], [seen] long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub first: f64,
    pub seen: f64,
}

/// The bars in a box [wide] by [tall], as the lines of two paths: what is kept, and what is left
/// out before `ends.0` and after `ends.1`. As far as [peaks] go, the rest not being read yet.
pub fn wave(peaks: &[f32], view: View, ends: (f64, f64), wide: f64, tall: f64) -> [String; 2] {
    let mut out = [String::new(), String::new()];
    if view.seen <= 0. || wide <= 0. {
        return out;
    }
    let each = view.seen / wide * APART;
    let middle = tall / 2.;
    let mut bar = (view.first / each).floor().max(0.) as usize;
    loop {
        let begin = bar as f64 * each;
        let centre = begin + each / 2.;
        let start = (begin / PEAK_MS) as usize;
        if start >= peaks.len() || centre > view.first + view.seen {
            return out;
        }
        bar += 1;
        if centre < view.first {
            continue;
        }
        let end = (((begin + each) / PEAK_MS) as usize).clamp(start + 1, peaks.len());
        let loudest = peaks[start..end].iter().fold(0f32, |most, &peak| most.max(peak));
        let half = f64::from(loudest.min(1.)).max(LEAST) * (middle - SHORT);
        let x = (centre - view.first) / view.seen * wide;
        let kept = (ends.0..=ends.1).contains(&centre);
        let _ = write!(out[usize::from(!kept)], "M{x:.2} {:.2}V{:.2}", middle - half, middle + half);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(path: &str) -> Vec<(f64, f64)> {
        path.split('M').skip(1).map(|bar| {
            let (x, rest) = bar.split_once(' ').unwrap();
            let (top, foot) = rest.split_once('V').unwrap();
            (x.parse().unwrap(), foot.parse::<f64>().unwrap() - top.parse::<f64>().unwrap())
        }).collect()
    }

    #[test]
    fn what_is_left_out_is_drawn_apart_from_what_is_kept() {
        let whole = View { first: 0., seen: 10_000. };
        let [kept, out] = wave(&[1.; 1_000], whole, (2_500., 7_500.), 350., 72.);
        let (kept, out) = (bars(&kept), bars(&out));
        assert_eq!((kept.len(), out.len()), (50, 50));
        assert!(kept.iter().all(|&(x, tall)| (87.5..=262.5).contains(&x) && tall == 60.));
        // Half read, half drawn.
        assert_eq!(wave(&[1.; 500], whole, (0., 10_000.), 350., 72.).map(|path| bars(&path).len()), [50, 0]);
    }

    /// The view a little further on: the same bars, as tall, a little further back.
    #[test]
    fn a_bar_is_the_same_sound_wherever_the_view_is() {
        let peaks: Vec<f32> = (0..2_000).map(|n| (n * 37 % 100) as f32 / 100.).collect();
        let seen = |first: f64| bars(&wave(&peaks, View { first, seen: 8_000. }, (0., 20_000.), 448., 72.)[0]);
        let (one, two) = (seen(3_000.), seen(3_010.));
        for (x, tall) in &two[2..two.len() - 2] {
            assert!(one.iter().any(|(was, high)| (was - x - 0.56).abs() < 0.02 && high == tall), "the bar at {x}");
        }
    }
}

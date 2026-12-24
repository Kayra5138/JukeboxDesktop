//! The spring the strip of songs settles on once let go, React Native's (Animated.spring with
//! `bounciness` and `speed`, which the phone's TrackStrip uses): its stiffness and damping from
//! those two (SpringConfig.fromBouncinessAndSpeed) and the closed form of a damped oscillator
//! its SpringAnimation.onUpdate draws a frame at, resting where it is within a thousandth of a
//! point of home and slower than a thousandth. Held to React Native's own code, run on the
//! phone's copy of it (data/mini.json).

/// How fast the strip's springs are (`speed`), both of them.
pub const SPEED: f64 = 16.;
/// Back to the song it was on: a little past and back (`bounciness: 4`).
pub const BACK: f64 = 4.;
/// Home on the next song: straight there (`bounciness: 0`).
pub const ON: f64 = 0.;

/// Where it is taken to have stopped, React Native's `restDisplacementThreshold` and
/// `restSpeedThreshold`.
const REST: f64 = 0.001;

/// Stiffness and damping for a [bounciness] and a [speed] (fromBouncinessAndSpeed), the mass one.
pub fn from_bounciness_and_speed(bounciness: f64, speed: f64) -> (f64, f64) {
    let normalize = |value: f64, start: f64, end: f64| (value - start) / (end - start);
    let project_normal = |n: f64, start: f64, end: f64| start + n * (end - start);
    let linear = |t: f64, start: f64, end: f64| t * end + (1. - t) * start;
    let quadratic_out = |t: f64, start: f64, end: f64| linear(2. * t - t * t, start, end);
    let friction1 = |x: f64| 0.0007 * x.powi(3) - 0.031 * x.powi(2) + 0.64 * x + 1.28;
    let friction2 = |x: f64| 0.000044 * x.powi(3) - 0.006 * x.powi(2) + 0.36 * x + 2.;
    let friction3 = |x: f64| 0.00000045 * x.powi(3) - 0.000332 * x.powi(2) + 0.1078 * x + 5.84;
    let no_bounce = |tension: f64| {
        if tension <= 18. {
            friction1(tension)
        } else if tension <= 44. {
            friction2(tension)
        } else {
            friction3(tension)
        }
    };
    let b = project_normal(normalize(bounciness / 1.7, 0., 20.), 0., 0.8);
    let s = normalize(speed / 1.7, 0., 20.);
    let tension = project_normal(s, 0.5, 200.);
    let friction = quadratic_out(b, no_bounce(tension), 0.01);
    ((tension - 30.) * 3.62 + 194., (friction - 8.) * 3. + 25.)
}

/// A spring home to nought from [from], let go at [velocity] in the units React Native is given
/// it in (the strip gives it the pointer's points a millisecond, as the phone does).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    stiffness: f64,
    damping: f64,
    from: f64,
    velocity: f64,
    /// When it comes to rest, in milliseconds after it was let go.
    rest: u64,
}

impl Spring {
    pub fn new(bounciness: f64, from: f64, velocity: f64) -> Spring {
        let (stiffness, damping) = from_bounciness_and_speed(bounciness, SPEED);
        let mut spring = Spring { stiffness, damping, from, velocity, rest: 0 };
        spring.rest = (1..=10_000).find(|ms| spring.rests(*ms as f64 / 1000.)).unwrap_or(10_000);
        spring
    }

    /// Where it is and how fast it goes [seconds] after it was let go (onUpdate).
    pub fn at(&self, seconds: f64) -> (f64, f64) {
        let (c, k) = (self.damping, self.stiffness);
        let v0 = -self.velocity;
        let zeta = c / (2. * k.sqrt());
        let omega0 = k.sqrt();
        let x0 = -self.from;
        let t = seconds;
        if zeta < 1. {
            let omega1 = omega0 * (1. - zeta * zeta).sqrt();
            let envelope = (-zeta * omega0 * t).exp();
            let (sin, cos) = (omega1 * t).sin_cos();
            let position = -envelope * (((v0 + zeta * omega0 * x0) / omega1) * sin + x0 * cos);
            let velocity = zeta * omega0 * envelope * ((sin * (v0 + zeta * omega0 * x0)) / omega1 + x0 * cos)
                - envelope * (cos * (v0 + zeta * omega0 * x0) - omega1 * x0 * sin);
            (position, velocity)
        } else {
            let envelope = (-omega0 * t).exp();
            let position = -envelope * (x0 + (v0 + omega0 * x0) * t);
            let velocity = envelope * (v0 * (t * omega0 - 1.) + t * x0 * (omega0 * omega0));
            (position, velocity)
        }
    }

    fn rests(&self, seconds: f64) -> bool {
        let (position, velocity) = self.at(seconds);
        position.abs() <= REST && velocity.abs() <= REST
    }

    /// When it has come to rest, in milliseconds: the first of them it is still at, home.
    pub fn rest_ms(&self) -> u64 {
        self.rest
    }

    /// Where it is [ms] after it was let go: home once it rests.
    pub fn place(&self, ms: u64) -> f64 {
        if ms >= self.rest { 0. } else { self.at(ms as f64 / 1000.).0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mini::tests::data;

    /// Every spring the phone's strip makes goes through the places React Native's own code
    /// draws, frame by frame, and comes to rest within a frame of where it does.
    #[test]
    fn springs_as_react_native_does() {
        for case in data()["springs"].as_array().unwrap() {
            let bounciness = case["bounciness"].as_f64().unwrap();
            assert_eq!(case["speed"].as_f64(), Some(SPEED));
            let (stiffness, damping) = from_bounciness_and_speed(bounciness, SPEED);
            assert!((stiffness - case["stiffness"].as_f64().unwrap()).abs() < 1e-9);
            assert!((damping - case["damping"].as_f64().unwrap()).abs() < 1e-9);
            let spring = Spring::new(bounciness, case["from"].as_f64().unwrap(), case["velocity"].as_f64().unwrap());
            let frames = case["frames"].as_array().unwrap();
            // The last frame is React Native putting it home once it rests.
            for frame in &frames[..frames.len() - 1] {
                let (seconds, place) = (frame[0].as_f64().unwrap(), frame[1].as_f64().unwrap());
                assert!((spring.at(seconds).0 - place).abs() < 1e-9, "{bounciness} at {seconds}: {place}");
            }
            let rested = frames[frames.len() - 1][0].as_f64().unwrap() * 1000.;
            let step = case["frameMs"].as_f64().unwrap().min(64.);
            let rest = spring.rest_ms() as f64;
            assert!(rest <= rested + 1e-6 && rest > rested - step - 1e-6, "{bounciness}: rests at {rest}, React Native at {rested}");
        }
    }
}

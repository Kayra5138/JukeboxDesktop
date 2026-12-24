//! The bar pulled sideways through the song or for the volume, the phone's useBarSwipe.ts and
//! barPull.ts: the place in the song is where the pointer is along the whole bar, its left edge
//! the start and its right the end, shown as it goes and gone to when it is let go; the volume
//! is set as it goes, a strip's width for all of it, a step at a time. What it says meanwhile
//! stands in place of the line under the name, a second once let go and then fades. Held to
//! the phone's own handlers, run on made-up pulls (data/mini.json).

use crate::text::js_round;

/// How long what a pull said stays once let go, and how long it takes to fade and the line
/// under the name to come back (LINGER_MS, FADE_MS).
pub const LINGER_MS: u64 = 1000;
pub const FADE_MS: u64 = 220;

/// Where in a song [duration] seconds long a pointer at [x] is, along a bar from [left] that is
/// [width] across (placeAt).
pub fn place_at(x: f64, left: f64, width: f64, duration: f64) -> f64 {
    if width <= 0. || duration <= 0. {
        return 0.;
    }
    within(((x - left) / width) * duration, duration)
}

/// Where in a song [duration] seconds long [at] is, kept within it (within).
pub fn within(at: f64, duration: f64) -> f64 {
    at.min(if duration > 0. { duration } else { 0. }).max(0.)
}

/// A time as the phone writes it beside a place in the song (durationLabel): minutes and
/// seconds, hours where it has them; nothing for no time.
pub fn duration_label(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s >= 0.) else { return String::new() };
    let total = seconds.floor() as u64;
    let (minutes, rest) = (total / 60, total % 60);
    if minutes >= 60 { format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60) } else { format!("{minutes}:{rest:02}") }
}

/// What is pulled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pulling {
    Seek,
    Volume,
}

/// A pull under way: what it is at, in seconds of the song or steps of the volume, out of all
/// there are; the pointer's way so far; and what it is measured along.
#[derive(Clone, Debug)]
pub struct Pull {
    pub does: Pulling,
    pub at: f64,
    pub most: f64,
    last_dx: f64,
    last_step: i64,
    /// The whole bar's left edge and its width, for a pull through the song.
    left: f64,
    across: f64,
    /// The strip's width, for a pull of the volume.
    width: f64,
}

impl Pull {
    /// Through a song [duration] long, from [position], along a bar from [left] [across] wide.
    pub fn seek(position: f64, duration: f64, left: f64, across: f64) -> Pull {
        Pull { does: Pulling::Seek, at: position, most: duration, last_dx: 0., last_step: -1, left, across, width: 0. }
    }

    /// The volume from [step] of [steps], a strip [width] wide for all of it.
    pub fn volume(step: u32, steps: u32, width: f64) -> Pull {
        Pull { does: Pulling::Volume, at: f64::from(step), most: f64::from(steps), last_dx: 0., last_step: i64::from(step), left: 0., across: 0., width }
    }

    /// The pointer gone [dx] from where the pull began, at [x] along the window: the step the
    /// volume is to be set to, where it has come to another (onPanResponderMove).
    pub fn moved(&mut self, dx: f64, x: f64) -> Option<u32> {
        let step = dx - self.last_dx;
        self.last_dx = dx;
        match self.does {
            Pulling::Seek => {
                if self.across > 0. {
                    self.at = place_at(x, self.left, self.across, self.most);
                }
                None
            }
            Pulling::Volume => {
                let by = if self.width > 0. { (step / self.width) * self.most } else { 0. };
                self.at = (self.at + by).min(self.most).max(0.);
                let rounded = js_round(self.at) as i64;
                (rounded != self.last_step).then(|| {
                    self.last_step = rounded;
                    rounded.max(0) as u32
                })
            }
        }
    }

    /// What is shown of it: the place in the song, or the volume's step it is at.
    pub fn shown(&self) -> f64 {
        match self.does {
            Pulling::Seek => self.at,
            Pulling::Volume => js_round(self.at),
        }
    }

    /// How much of the way along it is, for the line along the bar.
    pub fn share(&self, value: f64) -> f64 {
        if self.most > 0. { value / self.most } else { 0. }
    }

    /// What it says meanwhile, for [value]: where in the song of how long, or how loud, with the
    /// language's [volume] line (`{share}` where the share goes) and its way of writing a share.
    pub fn said(&self, value: f64, volume: &str, format: &crate::words::format::Format) -> String {
        match self.does {
            Pulling::Seek => format!("{} / {}", duration_label(Some(value)), duration_label(Some(self.most))),
            Pulling::Volume => {
                let share = js_round(if self.most > 0. { (value / self.most) * 100. } else { 0. });
                crate::words::put(volume, &[("share", &format.percent(share))])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mini::tests::data;

    /// Its measures are the phone's.
    #[test]
    fn lingers_as_the_phone() {
        let data = data();
        assert_eq!(data["pull"]["lingerMs"].as_u64(), Some(LINGER_MS));
        assert_eq!(data["pull"]["fadeMs"].as_u64(), Some(FADE_MS));
    }

    /// A place along the bar is the phone's place in the song, and a time is written as it writes it.
    #[test]
    fn places_as_the_phone() {
        let data = data();
        for case in data["pull"]["places"].as_array().unwrap() {
            let got = place_at(case["x"].as_f64().unwrap(), case["left"].as_f64().unwrap(), case["width"].as_f64().unwrap(), case["duration"].as_f64().unwrap());
            assert!((got - case["at"].as_f64().unwrap()).abs() < 1e-9, "{case}");
        }
        for case in data["pull"]["withins"].as_array().unwrap() {
            assert_eq!(within(case["at"].as_f64().unwrap(), case["duration"].as_f64().unwrap()), case["within"].as_f64().unwrap(), "{case}");
        }
        for case in data["pull"]["labels"].as_array().unwrap() {
            assert_eq!(duration_label(case[0].as_f64()), case[1].as_str().unwrap(), "{case}");
        }
    }

    /// A pull is the bar's where the phone's would be: only through the song or for the volume.
    #[test]
    fn claims_as_the_phone() {
        for case in data()["pull"]["claims"].as_array().unwrap() {
            let does = case["does"].as_str().unwrap();
            let pulls = matches!(does, "seek" | "volume");
            let got = pulls && crate::mini::strip::claims(case["dx"].as_f64().unwrap(), case["dy"].as_f64().unwrap(), 1., true);
            assert_eq!(got, case["claims"].as_bool().unwrap(), "{case}");
        }
    }

    /// Each step of a made-up pull reads what the phone's does: the volume set as it goes, what
    /// is said and how far along the line, in English as the phone was asked in.
    #[test]
    fn pulls_as_the_phone() {
        let english = crate::words::place_of("en").unwrap();
        let format = crate::words::format::of(english);
        let volume = crate::words::part_in::<crate::next::words::Words>(english, "next").mini.volume.clone();
        for case in data()["pull"]["pulls"].as_array().unwrap() {
            let number = |key: &str| case[key].as_f64().unwrap();
            let mut pull = match case["does"].as_str().unwrap() {
                "seek" => Pull::seek(number("at"), number("most"), number("left"), number("across")),
                _ => Pull::volume(number("at") as u32, number("most") as u32, number("width")),
            };
            let said = case["said"].as_array().unwrap();
            let shown = |pull: &Pull, value: f64, at: usize| {
                assert!((pull.share(value) - said[at]["share"].as_f64().unwrap()).abs() < 1e-9, "{case} {at}");
                assert_eq!(pull.said(value, &volume, &format), said[at]["said"].as_str().unwrap(), "{case} {at}");
            };
            shown(&pull, pull.at, 0);
            let mut set = Vec::new();
            for (at, x) in case["xs"].as_array().unwrap().iter().enumerate() {
                let x = x.as_f64().unwrap();
                set.extend(pull.moved(x - number("from"), x));
                shown(&pull, pull.shown(), at + 1);
            }
            let wanted: Vec<u32> = case["set"].as_array().unwrap().iter().map(|step| step.as_u64().unwrap() as u32).collect();
            assert_eq!(set, wanted, "{case}");
            assert!((pull.at - number("end")).abs() < 1e-9, "{case}");
        }
    }
}

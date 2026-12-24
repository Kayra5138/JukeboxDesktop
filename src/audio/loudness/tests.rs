//! The phone's own cases (GainTest.kt, ReplayGainTagsTest.kt, LoudnessMeterTest.kt), held to the
//! same answers here, and the meter against the known test signals of EBU Tech 3341.

use std::collections::HashMap;

use ebur128::{EbuR128, Mode};

use super::measure::{gain_of, read_tags};
use super::normaliser::hearing_order;
use super::store::{from_json, to_json};
use super::*;

fn track(id: &str, album: Option<&str>, number: i64, seconds: f64) -> Queued {
    Queued { id: id.into(), album: album.map(str::to_owned), folder: Some("Music/A/".into()), track_number: number, duration_sec: seconds }
}

fn on(id: &str, number: i64) -> Queued {
    track(id, Some("Record"), number, 200.)
}

fn gain(track_db: f32, track_peak: Option<f32>) -> FileGain {
    FileGain { track_db, track_peak, album_db: None, album_peak: None, measured: false }
}

#[test]
fn a_boost_keeps_its_headroom() {
    assert_eq!(applied_db(-7.5, Some(1.)), -7.5);
    assert_eq!(applied_db(-7.5, None), -7.5);
    let peak = 0.5012;
    assert!((applied_db(9., Some(peak)) - 5.).abs() < 0.01);
    assert_eq!(applied_db(3., Some(peak)), 3.);
    let after = 20. * (peak * factor(applied_db(9., Some(peak)))).log10();
    assert!((after + HEADROOM_DB).abs() < 0.01);
    assert_eq!(applied_db(4., Some(1.)), 0.);
    assert_eq!(applied_db(4., Some(1.2)), 0.);
    assert_eq!(applied_db(6., None), 0.);
    assert_eq!(applied_db(40., Some(0.001)), MOST_BOOST_DB);
    assert_eq!(applied_db(-90., Some(1.)), MOST_CUT_DB);
    assert_eq!(factor(0.), 1.);
    assert!((factor(-6.) - 0.501_187).abs() < 1e-5);
}

#[test]
fn a_record_is_its_songs_in_order() {
    assert!(follows(&on("a", 1), &on("b", 2)));
    assert!(!follows(&on("a", 1), &on("b", 3)));
    assert!(follows(&on("a", 1012), &on("b", 2001)));
    assert!(follows(&on("a", 0), &on("b", 0)));
    assert!(!follows(&track("a", None, 1, 200.), &track("b", None, 2, 200.)));
    assert!(follows(&track("a", Some(" record "), 1, 200.), &on("b", 2)));
    let elsewhere = Queued { folder: Some("Music/B/".into()), ..on("b", 2) };
    assert!(!follows(&on("a", 1), &elsewhere));
    assert!(!follows(&on("a", 1), &on("a", 2)));
    let order = [track("x", Some("Other"), 4, 200.), on("a", 1), on("b", 2), on("c", 3), track("y", None, 0, 200.)];
    assert_eq!(album_run(&order, 2), 1..=3);
    assert_eq!(album_run(&order, 0), 0..=0);
}

#[test]
fn a_record_shares_one_gain() {
    let quiet = gain(4., Some(0.3));
    let loud = gain(-8., Some(0.9));
    let order = [on("a", 1), on("b", 2)];
    let known: HashMap<&str, FileGain> = [("a", quiet), ("b", loud)].into();
    let lookup = |id: &str| known.get(id).copied();
    assert_eq!(decided_db(&order, 0, lookup), decided_db(&order, 1, lookup));
    let first = decided_db(&order, 0, lookup);
    assert!(first < -4. && first > -8., "{first}");

    let reference = REFERENCE_LUFS as f32;
    let known: HashMap<&str, FileGain> = [("a", gain(reference + 10., Some(0.1))), ("b", gain(reference + 20., Some(0.1)))].into();
    let album = album_gain(&order, |id| known.get(id).copied()).unwrap();
    assert!((f64::from(album.track_db) - (REFERENCE_LUFS + 12.596)).abs() < 0.01);
    let uneven = [track("a", Some("Record"), 1, 30.), track("b", Some("Record"), 2, 600.)];
    assert!(album_gain(&uneven, |id| known.get(id).copied()).unwrap().track_db > album.track_db);

    let three = [on("a", 1), on("b", 2), on("c", 3)];
    let known: HashMap<&str, FileGain> = [("a", quiet), ("b", loud)].into();
    let lookup = |id: &str| known.get(id).copied();
    assert_eq!(album_gain(&three, lookup), None);
    assert_eq!(decided_db(&three, 0, lookup), 4.);
    assert_eq!(decided_db(&three, 1, lookup), -8.);
    assert_eq!(decided_db(&three, 2, lookup), 0.);

    let tagged = FileGain { track_db: 2., track_peak: Some(0.5), album_db: Some(-5.), album_peak: Some(0.98), measured: false };
    assert_eq!(decided_db(&order, 0, |id| (id == "a").then_some(tagged)), -5.);
    let apart = [on("a", 1), track("z", Some("Elsewhere"), 4, 200.)];
    assert_eq!(decided_db(&apart, 0, |_| Some(FileGain { track_db: -2., ..tagged })), -2.);

    let known: HashMap<&str, FileGain> = [("a", gain(9., Some(0.2))), ("b", gain(9., Some(0.7)))].into();
    let lookup = |id: &str| known.get(id).copied();
    assert_eq!(decided_db(&order[..1], 0, lookup), 9.);
    let together = decided_db(&order, 0, lookup);
    assert!((together - (-HEADROOM_DB - 20. * 0.7f32.log10())).abs() < 0.01);
    let known: HashMap<&str, FileGain> = [("a", gain(9., Some(0.2))), ("b", gain(9., None))].into();
    assert_eq!(decided_db(&order, 0, |id| known.get(id).copied()), 0.);
}

#[test]
fn reads_the_gains_however_spelt() {
    let pairs = |all: &[(&str, &str)]| all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    let read = read_tags(&pairs(&[
        ("REPLAYGAIN_TRACK_GAIN", "-6.48 dB"),
        ("REPLAYGAIN_TRACK_PEAK", "0.988525"),
        ("REPLAYGAIN_ALBUM_GAIN", "-7.02 dB"),
        ("REPLAYGAIN_ALBUM_PEAK", "1.000000"),
    ]))
    .unwrap();
    assert!((read.track_db + 6.48).abs() < 0.001 && (read.album_db.unwrap() + 7.02).abs() < 0.001);
    assert_eq!(read.album_peak, Some(1.));
    assert!(!read.measured);
    for (name, value, want) in [("replaygain_track_gain", "+3.2 dB", 3.2), ("ReplayGain_Track_Gain", "3.2dB", 3.2), (" REPLAYGAIN_TRACK_GAIN ", " -3,2 dB", -3.2), ("REPLAYGAIN_TRACK_GAIN", "-4", -4.)] {
        assert!((read_tags(&pairs(&[(name, value)])).unwrap().track_db - want).abs() < 0.001, "{name} {value}");
    }
    assert_eq!(read_tags(&[]), None);
    assert_eq!(read_tags(&pairs(&[("REPLAYGAIN_TRACK_GAIN", "loud")])), None);
    assert_eq!(read_tags(&pairs(&[("REPLAYGAIN_TRACK_PEAK", "0.9")])), None);
    let unmeasured = read_tags(&pairs(&[("REPLAYGAIN_TRACK_GAIN", "-2.0 dB"), ("REPLAYGAIN_TRACK_PEAK", "0")])).unwrap();
    assert_eq!((unmeasured.track_peak, unmeasured.album_db), (None, None));
    let album_only = read_tags(&pairs(&[("REPLAYGAIN_ALBUM_GAIN", "-5.5 dB")])).unwrap();
    assert_eq!((album_only.track_db, album_only.album_db), (-5.5, Some(-5.5)));
    let opus = read_tags(&pairs(&[("R128_TRACK_GAIN", "-1280"), ("R128_ALBUM_GAIN", "256")])).unwrap();
    assert!(opus.track_db.abs() < 0.001 && (opus.album_db.unwrap() - 6.).abs() < 0.001);
    assert_eq!(read_tags(&pairs(&[("R128_TRACK_GAIN", "0"), ("REPLAYGAIN_TRACK_GAIN", "-9 dB")])).unwrap().track_db, -9.);
}

#[test]
fn what_is_kept_reads_back() {
    let all = FileGain { track_db: -3.25, track_peak: Some(0.5), album_db: Some(-4.), album_peak: Some(0.9), measured: true };
    assert_eq!(from_json(&to_json(&all)), Some(all));
    let bare = gain(1.5, None);
    assert_eq!(from_json(&to_json(&bare)), Some(bare));
    assert_eq!(from_json(&serde_json::json!({ "p": 0.5 })), None);
}

/// A sine of [hz] at [level] dBFS in both channels for [seconds], measured.
fn reading(rate: u32, hz: f64, level: f64, seconds: f64) -> f64 {
    let mut meter = EbuR128::new(2, rate, Mode::I | Mode::SAMPLE_PEAK).unwrap();
    play(&mut meter, rate, hz, level, seconds);
    meter.loudness_global().unwrap()
}

fn play(meter: &mut EbuR128, rate: u32, hz: f64, level: f64, seconds: f64) {
    let amplitude = 10f64.powf(level / 20.);
    let frames = (f64::from(rate) * seconds) as usize;
    let samples: Vec<f32> = (0..frames)
        .flat_map(|i| {
            let v = (amplitude * (2. * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin()) as f32;
            [v, v]
        })
        .collect();
    meter.add_frames_f32(&samples).unwrap();
}

/// The meter reads EBU Tech 3341's signals as the standard and the phone's own meter do: a
/// stereo 1 kHz sine reads its own level at every rate music comes in, a level change is
/// followed decibel for decibel, silence has no loudness, and a quiet opening and close are
/// gated out of a loud song.
#[test]
fn measures_the_test_signals() {
    for rate in [44_100, 48_000, 96_000] {
        assert!((reading(rate, 1_000., -23., 20.) + 23.).abs() < 0.1, "{rate}");
    }
    assert!((reading(48_000, 1_000., -33., 20.) + 33.).abs() < 0.1);
    assert!((reading(48_000, 1_000., -5., 10.) - reading(48_000, 1_000., -23., 10.) - 18.).abs() < 0.01);

    let mut silent = EbuR128::new(2, 48_000, Mode::I | Mode::SAMPLE_PEAK).unwrap();
    silent.add_frames_f32(&vec![0.; 96_000]).unwrap();
    assert_eq!(gain_of(&silent, false).track_db, 0.);
    assert_eq!(gain_of(&silent, false).track_peak, Some(0.));

    let mut gated = EbuR128::new(2, 48_000, Mode::I | Mode::SAMPLE_PEAK).unwrap();
    play(&mut gated, 48_000, 1_000., -36., 10.);
    play(&mut gated, 48_000, 1_000., -23., 60.);
    play(&mut gated, 48_000, 1_000., -36., 10.);
    assert!((gated.loudness_global().unwrap() + 23.).abs() < 0.1);

    // What it comes to: a song at -23 is five decibels under music's level, its peak the sine's.
    let mut song = EbuR128::new(2, 44_100, Mode::I | Mode::SAMPLE_PEAK).unwrap();
    play(&mut song, 44_100, 1_000., -23., 10.);
    let found = gain_of(&song, false);
    assert!((found.track_db - 5.).abs() < 0.1 && found.measured);
    assert!((found.track_peak.unwrap() - 10f32.powf(-23. / 20.)).abs() < 1e-3);
    assert_eq!(gain_of(&song, true).track_peak, None, "a file cut short has no known peak");
}

/// A ramp walks in a straight line and lands exactly, is not set off again by being told what
/// it knows, and so has no step bigger than its slope.
#[test]
fn a_gain_ramp_has_no_step() {
    let mut ramp = GainRamp::default();
    assert!(ramp.idle());
    ramp.snap(0.5);
    ramp.head(1.0, 100);
    let mut last = 0.5;
    for _ in 0..50 {
        let now = ramp.next();
        assert!((now - last - 0.005).abs() < 1e-6);
        last = now;
        ramp.head(1.0, 100);
    }
    for _ in 0..50 {
        last = ramp.next();
    }
    assert_eq!(last, 1.0);
    assert!(ramp.idle());
}

/// A song's levelling snaps to its gain at its start and walks to a new one after, twenty
/// milliseconds for a change and three seconds for a gain that came late.
#[test]
fn a_song_is_levelled_from_its_first_frame() {
    let _alone = super::TESTS_LEVELLING.lock().unwrap_or_else(|e| e.into_inner());
    let id = "levelling-test-song";
    publish(Some(Levels { by_id: [(id.to_owned(), Applied { gain: 0.5, late: false })].into() }));
    let mut levelling = Levelling::default();
    assert_eq!(levelling.next(id, 48_000), 0.5);
    for _ in 0..600 {
        levelling.next(id, 48_000);
    }
    publish(Some(Levels { by_id: [(id.to_owned(), Applied { gain: 1., late: true })].into() }));
    let gains: Vec<f32> = (0..48_000 * 4).map(|_| levelling.next(id, 48_000)).collect();
    let steepest = gains.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
    assert!(steepest < 0.5 / (48_000. * 3.) * 1.05, "{steepest}");
    assert_eq!(*gains.last().unwrap(), 1.);
    publish(None);
}

/// The queue is looked at either side of the song playing, round from the end as the player
/// goes, every song once.
#[test]
fn hears_the_queue_around_the_song() {
    assert_eq!(hearing_order(0, 0), (vec![], 0));
    assert_eq!(hearing_order(1, 0), (vec![0], 0));
    assert_eq!(hearing_order(5, 0), (vec![3, 4, 0, 1, 2], 2));
    let (order, centre) = hearing_order(500, 10);
    assert_eq!((order.len(), centre, order[centre], order[centre + 1], order[centre - 1]), (121, 60, 10, 11, 9));
}

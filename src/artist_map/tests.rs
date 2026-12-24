//! The phone's artistMap.test.ts, case for case.

use std::collections::HashMap;

use super::*;

fn artist(key: &str, track_ids: &[String], genre: Option<&str>) -> MapInput {
    MapInput { key: key.into(), name: key.into(), track_ids: track_ids.to_vec(), genre: genre.map(String::from) }
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn node<'a>(layout: &'a ArtistMapLayout, key: &str) -> &'a MapNode {
    layout.nodes.iter().find(|n| n.key == key).unwrap()
}

#[test]
fn two_artists_are_joined_for_each_song_they_share() {
    let links = links_of(&[artist("a", &ids(&["1", "2", "3"]), None), artist("b", &ids(&["2", "3"]), None), artist("c", &ids(&["4"]), None)]);
    assert_eq!(links, [MapLink { a: 0, b: 1, weight: 2 }]);
}

#[test]
fn an_artist_is_filed_under_the_genre_most_of_their_songs_name() {
    assert_eq!(most_named([Some("Rock"), Some("pop"), Some("rock"), None]), Some("rock".into()));
    assert_eq!(most_named([None, Some("  ")]), None);
}

#[test]
fn an_artist_with_more_songs_is_drawn_bigger() {
    assert!(radius_for(20) > radius_for(2));
    assert!(radius_for(1) > 0.);
}

#[test]
fn everybody_is_laid_out_apart_the_same_way_every_time() {
    let mut artists: Vec<MapInput> = (0..80)
        .map(|i| {
            let genre = [Some("rock"), Some("pop"), Some("jazz"), None][i % 4];
            artist(&format!("a{i}"), &(0..1 + i % 9).map(|n| format!("{i}-{n}")).collect::<Vec<_>>(), genre)
        })
        .collect();
    artists[1].track_ids.push("0-0".into());
    let first = layout_artist_map(&artists, LayoutOptions::default());
    let again = layout_artist_map(&artists, LayoutOptions::default());
    assert_eq!(first.nodes, again.nodes);
    let mut worst: f64 = 0.;
    for i in 0..first.nodes.len() {
        for j in i + 1..first.nodes.len() {
            let (a, b) = (&first.nodes[i], &first.nodes[j]);
            worst = worst.max(a.r + b.r - (a.x - b.x).hypot(a.y - b.y));
        }
    }
    assert!(worst < 4., "circles overlap by {worst}");
    for n in &first.nodes {
        assert!(n.x - n.r >= 0. && n.y - n.r >= 0.);
        assert!(n.x + n.r <= first.width && n.y + n.r <= first.height);
    }
    let mut genres: Vec<&str> = first.genres.iter().map(|g| g.name.as_str()).collect();
    genres.sort();
    assert_eq!(genres, ["jazz", "pop", "rock"]);
}

#[test]
fn a_ring_drawn_round_some_of_the_map_has_inside_it_those_whose_middles_are() {
    let square = [0., 0., 10., 0., 10., 10., 0., 10.];
    assert!(inside_ring(&square, 5., 5.));
    assert!(!inside_ring(&square, 15., 5.));
    let hook = [0., 0., 10., 0., 10., 10., 6., 10., 6., 4., 4., 4., 4., 10., 0., 10.];
    assert!(inside_ring(&hook, 2., 8.));
    assert!(!inside_ring(&hook, 5., 8.), "the bay is outside");
    assert!(!inside_ring(&[0., 0., 10., 10.], 5., 5.), "two points are no ring");
    assert_eq!(nodes_inside(&[(5., 5.), (20., 5.), (9., 1.)], &square), [0, 2]);
}

/// A few dozen artists in three genres, some of them sharing songs.
fn library(extra: Vec<MapInput>) -> Vec<MapInput> {
    let genres = ["rock", "pop", "jazz"];
    let mut out: Vec<MapInput> = (0..36)
        .map(|i| {
            let mut songs: Vec<String> = (0..1 + i % 7).map(|at| format!("s{i}-{at}")).collect();
            if i % 5 == 0 && i > 0 {
                songs.push(format!("s{}-0", i - 1));
            }
            artist(&format!("a{i}"), &songs, Some(genres[i % 3]))
        })
        .collect();
    out.extend(extra);
    out
}

fn moved(layout: &ArtistMapLayout, before: &ArtistMapLayout, key: &str) -> f64 {
    let (now, was) = (node(layout, key), node(before, key));
    let offset = layout.offset.unwrap();
    (now.x - offset.x - was.x).hypot(now.y - offset.y - was.y)
}

#[test]
fn laid_out_again_from_before_everybody_stays_about_where_they_were_and_a_newcomer_finds_a_place() {
    let first = layout_artist_map(&library(Vec::new()), LayoutOptions::default());
    let more = library(vec![artist("new", &ids(&["n1", "n2", "n3"]), Some("pop"))]);
    let again = layout_artist_map(&more, LayoutOptions { previous: Some(&first), ..LayoutOptions::default() });
    let mut shifts: Vec<f64> = first.nodes.iter().map(|n| moved(&again, &first, &n.key)).collect();
    shifts.sort_by(f64::total_cmp);
    assert!(shifts[shifts.len() / 2] < 2., "the middle one moved {}", shifts[shifts.len() / 2]);
    let newcomer = node(&again, "new");
    for n in again.nodes.iter().filter(|n| n.key != "new") {
        assert!((n.x - newcomer.x).hypot(n.y - newcomer.y) > n.r + newcomer.r - 4., "the newcomer is on top of somebody");
    }
}

#[test]
fn somebody_put_by_hand_is_kept_from_the_middle_of_their_genre_and_the_rest_out_of_their_way() {
    let first = layout_artist_map(&library(Vec::new()), LayoutOptions::default());
    let target = node(&first, "a7");
    let pin = pin_of(&first, target.genre.as_deref(), target.x + 300., target.y - 120.).unwrap();
    let pins = HashMap::from([("a7".to_string(), pin.clone())]);
    let again = layout_artist_map(&library(Vec::new()), LayoutOptions { previous: Some(&first), pins: Some(&pins), ..LayoutOptions::default() });
    let held = node(&again, "a7");
    let disc = again.discs.as_ref().unwrap().iter().find(|d| d.name == pin.genre).unwrap();
    assert!((held.x - (disc.x + pin.dx)).abs() < 0.01 && (held.y - (disc.y + pin.dy)).abs() < 0.01);
    let anew = layout_artist_map(&library(Vec::new()), LayoutOptions { pins: Some(&pins), ..LayoutOptions::default() });
    let there = node(&anew, "a7");
    let home = anew.discs.as_ref().unwrap().iter().find(|d| d.name == pin.genre).unwrap();
    assert!((there.x - (home.x + pin.dx)).abs() < 0.01 && (there.y - (home.y + pin.dy)).abs() < 0.01);
    for n in anew.nodes.iter().filter(|n| n.key != "a7") {
        assert!((n.x - there.x).hypot(n.y - there.y) > n.r + there.r - 4., "{} is on top of the one held", n.key);
    }
}

#[test]
fn nothing_is_drawn_for_nobody() {
    let empty = layout_artist_map(&[], LayoutOptions::default());
    assert_eq!(empty, ArtistMapLayout { discs: Some(Vec::new()), offset: Some(Offset::default()), ..ArtistMapLayout::default() });
}

/// Kept as the phone keeps it, read back the same; the same library the same signature.
#[test]
fn a_map_is_kept_and_read_back() {
    let first = layout_artist_map(&library(Vec::new()), LayoutOptions::default());
    let kept: ArtistMapLayout = serde_json::from_str(&serde_json::to_string(&first).unwrap()).unwrap();
    // To the last bit or two of each figure: serde_json reads a float back that near.
    assert_eq!((kept.nodes.len(), kept.links, kept.discs.as_ref().map(Vec::len)), (first.nodes.len(), first.links.clone(), first.discs.as_ref().map(Vec::len)));
    assert!(kept.nodes.iter().zip(&first.nodes).all(|(a, b)| a.key == b.key && (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9));
    assert_eq!(signature_of(&library(Vec::new())), signature_of(&library(Vec::new())));
    assert_ne!(signature_of(&library(Vec::new())), signature_of(&library(vec![artist("x", &ids(&["1"]), None)])));
}

/// Put down by hand, nobody else moves: let go on top of somebody, they sit in
/// the nearest place clear of everyone; the map moved to start at nought where they went past its
/// edge, everybody with it alike.
#[test]
fn putting_one_down_by_hand_moves_nobody_else() {
    let first = layout_artist_map(&library(Vec::new()), LayoutOptions::default());
    let (a, b) = (first.nodes.iter().position(|n| n.key == "a7").unwrap(), first.nodes.iter().position(|n| n.key == "a20").unwrap());
    for (x, y) in [(first.nodes[b].x + 2., first.nodes[b].y), (-200., 50.)] {
        let after = put_by_hand(&first, a, x, y);
        let shift = after.offset.unwrap();
        let moved: Vec<&str> = after
            .nodes
            .iter()
            .zip(&first.nodes)
            .filter(|(n, was)| (n.x - shift.x - was.x).hypot(n.y - shift.y - was.y) > 1e-9)
            .map(|(n, _)| n.key.as_str())
            .collect();
        assert_eq!(moved, ["a7"]);
        let put = &after.nodes[a];
        let away = (put.x - shift.x - x).hypot(put.y - shift.y - y);
        assert!(away <= SEAT_REACH * put.r + 1e-9, "never far from where it was let go: {away}");
        let clear = after.nodes.iter().filter(|n| n.key != "a7").all(|n| (n.x - put.x).hypot(n.y - put.y) >= n.r + put.r + PAD - 1e-6);
        // Where the map was moved to start at nought, taking that off again leaves a rounding.
        assert!(clear || away < 1e-9, "clear of everyone, or where it was let go");
        for n in &after.nodes {
            assert!(n.x - n.r >= 0. && n.y - n.r >= 0. && n.x + n.r <= after.width && n.y + n.r <= after.height);
        }
    }
}

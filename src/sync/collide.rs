//! A received file whose place is taken (docs/sync-protocol.md §8.1): the same song is matched
//! and nothing written; another is written beside it as `name (2).ext`, then `(3)`, never over
//! it.

/// What to do with a received file at a path already taken.
#[derive(Debug, PartialEq)]
pub enum Landing {
    /// The same song: nothing written, the two matched.
    Match,
    /// Written beside, under this name.
    Beside(String),
}

/// [have] the file there and [got] the one received, each (size, whole seconds); [name] the
/// file's name, [taken] whether a name is in use in its folder.
pub fn landing(have: (u64, i64), got: (u64, i64), name: &str, taken: impl Fn(&str) -> bool) -> Landing {
    if have.0 == got.0 && (have.1 - got.1).abs() <= 1 {
        return Landing::Match;
    }
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let beside = (2..).map(|n| format!("{stem} ({n}){ending}")).find(|candidate| !taken(candidate)).expect("some number is free");
    Landing::Beside(beside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::vectors;

    #[test]
    fn lands_as_the_vectors_say() {
        for case in vectors()["collisions"].as_array().unwrap() {
            let of = |side: &str| (case[side]["size"].as_u64().unwrap(), case[side]["dur_s"].as_i64().unwrap());
            let landed = landing(of("have"), of("got"), "Song.mp3", |name| name == "Song.mp3");
            match case["do"].as_str().unwrap() {
                "match" => assert_eq!(landed, Landing::Match, "{case}"),
                _ => assert_eq!(landed, Landing::Beside(case["name"].as_str().unwrap().into()), "{case}"),
            }
        }
        let taken = ["Song.mp3", "Song (2).mp3"];
        assert_eq!(landing((1, 1), (2, 1), "Song.mp3", |n| taken.contains(&n)), Landing::Beside("Song (3).mp3".into()));
        assert_eq!(landing((1, 1), (2, 1), "README", |n| n == "README"), Landing::Beside("README (2)".into()));
    }
}

//! Smart lists: a name and a few rules, and the songs that meet them (src/lib/lists/smart.ts in
//! the Android repo, ported whole: the editor's side of it too, which the window's editor of the
//! rules uses, src/lists/rules.rs).
//!
//! Nothing about the songs is written down: the rules are kept with the list
//! (`playlists.rules`, as the phone's writeSmartRules makes them), and the songs are worked out
//! from the library and the history every time the list is shown. Here is all of that working
//! out, with nothing of the database or the window in it; the test holds it to the phone's own
//! reading of made-up rules over a made-up library (data/lists.json).

use std::cmp::Ordering;
use std::collections::HashMap;

use serde_json::Value;

use crate::order::{canonical_label, rank_key};
use crate::text::fold_for_match;

/// A day, in the milliseconds the history is kept in.
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// What a rule asks about (SmartField), in the order the editor offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Tag,
    Artist,
    AlbumArtist,
    Album,
    Genre,
    Title,
    Year,
    Added,
    Plays,
    LastPlayed,
    Skips,
    Length,
}

/// Every field, in the order the editor offers them (SMART_FIELDS).
pub const FIELDS: [(&str, Field); 12] = [
    ("tag", Field::Tag),
    ("artist", Field::Artist),
    ("albumArtist", Field::AlbumArtist),
    ("album", Field::Album),
    ("genre", Field::Genre),
    ("title", Field::Title),
    ("year", Field::Year),
    ("added", Field::Added),
    ("plays", Field::Plays),
    ("lastPlayed", Field::LastPlayed),
    ("skips", Field::Skips),
    ("length", Field::Length),
];

/// How a rule asks it (SmartOp): words for names, numbers, and days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Is,
    IsNot,
    Contains,
    NotContains,
    More,
    Less,
    Between,
    Within,
    Before,
    Never,
}

/// Every way of asking, with its key as `playlists.rules` keeps it.
pub const OPS: [(&str, Op); 10] = [
    ("is", Op::Is),
    ("isNot", Op::IsNot),
    ("contains", Op::Contains),
    ("notContains", Op::NotContains),
    ("more", Op::More),
    ("less", Op::Less),
    ("between", Op::Between),
    ("within", Op::Within),
    ("before", Op::Before),
    ("never", Op::Never),
];

/// One rule, flat as the phone keeps it: [text] for the fields that are words, [value] and [to]
/// for the rest. [op] is None where the rule names a way of asking this version does not know,
/// which no field takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub field: Field,
    pub op: Option<Op>,
    pub text: String,
    pub value: f64,
    pub to: f64,
}

/// Which order a smart list is in, and so which of its songs a limit keeps (SmartOrder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartOrder {
    Random,
    MostPlayed,
    LeastPlayed,
    Newest,
    Oldest,
    Title,
}

/// Every order, in the order the editor offers them (SMART_ORDERS).
pub const ORDERS: [(&str, SmartOrder); 6] = [
    ("random", SmartOrder::Random),
    ("mostPlayed", SmartOrder::MostPlayed),
    ("leastPlayed", SmartOrder::LeastPlayed),
    ("newest", SmartOrder::Newest),
    ("oldest", SmartOrder::Oldest),
    ("title", SmartOrder::Title),
];

/// A smart list's rules (SmartRules).
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// Whether a song has to meet every rule (true), or one of them is enough.
    pub every: bool,
    pub rules: Vec<Rule>,
    /// How many songs at most, none for every one that qualifies.
    pub limit: Option<usize>,
    pub order: SmartOrder,
}

/// A smart list's rules as a new one starts: every song, in title order (emptyRules).
pub fn empty_rules() -> Rules {
    Rules { every: true, rules: Vec::new(), limit: None, order: SmartOrder::Title }
}

/// What a song has to say for itself to be asked about (SmartTrack): the library's song, with
/// what is known of it beyond its file (its genre and year from a lookup, its tags).
#[derive(Debug, Clone, Default)]
pub struct SmartTrack {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub tags: Vec<String>,
    pub added_at: Option<i64>,
    pub duration_sec: f64,
}

/// What was listened to, by song id (SmartStats). A song absent from a map was never played,
/// or never skipped.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub plays: HashMap<String, i64>,
    pub last_played: HashMap<String, i64>,
    pub skips: HashMap<String, i64>,
}

impl Field {
    /// As `playlists.rules` keeps it, and as the words name it.
    pub fn key(self) -> &'static str {
        FIELDS.iter().find(|(_, field)| *field == self).map_or("", |(key, _)| key)
    }
}

impl Op {
    pub fn key(self) -> &'static str {
        OPS.iter().find(|(_, op)| *op == self).map_or("", |(key, _)| key)
    }
}

impl SmartOrder {
    pub fn key(self) -> &'static str {
        ORDERS.iter().find(|(_, order)| *order == self).map_or("", |(key, _)| key)
    }
}

/// The ways each field can be asked about, the first being the one a new rule starts with (opsFor).
pub fn ops_for(field: Field) -> &'static [Op] {
    match field {
        Field::Tag => &[Op::Is, Op::IsNot],
        Field::Artist | Field::AlbumArtist | Field::Album | Field::Genre | Field::Title => {
            &[Op::Is, Op::IsNot, Op::Contains, Op::NotContains]
        }
        Field::Year | Field::Plays | Field::Skips | Field::Length => &[Op::More, Op::Less, Op::Between],
        Field::Added => &[Op::Within, Op::Before],
        Field::LastPlayed => &[Op::Within, Op::Before, Op::Never],
    }
}

/// Whether [field] is answered in words rather than in a number (asksWords).
pub fn asks_words(field: Field) -> bool {
    ops_for(field).contains(&Op::Is)
}

/// The numbers a field's value may be, and where a new rule starts (rangeOf): min, max, start.
pub fn range_of(field: Field) -> (f64, f64, f64) {
    match field {
        Field::Year => (1000., 3000., 2000.),
        Field::Plays => (0., 100_000., 5.),
        Field::Skips => (0., 100_000., 2.),
        Field::Length => (0., 1_000., 5.),
        Field::Added | Field::LastPlayed => (1., 36_500., 30.),
        _ => (0., 0., 0.),
    }
}

/// JavaScript's Number.isInteger.
fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.
}

/// Why a rule cannot be asked yet (RuleProblem): nothing typed to look for, a number out of its
/// range, the second end before the first, or a way of asking its field does not take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Text,
    Value,
    Range,
    Op,
}

// The phone's word for each, which its answers in the test are written in.
#[cfg(any(test, feature = "testing"))]
impl Problem {
    pub fn key(self) -> &'static str {
        match self {
            Problem::Text => "text",
            Problem::Value => "value",
            Problem::Range => "range",
            Problem::Op => "op",
        }
    }
}

/// Why [rule] cannot be asked yet, none where it can (ruleProblem).
pub fn rule_problem(rule: &Rule) -> Option<Problem> {
    let Some(op) = rule.op.filter(|op| ops_for(rule.field).contains(op)) else { return Some(Problem::Op) };
    // Folded as it will be matched, so that a word of nothing but punctuation is not taken for one.
    if rule.field == Field::Tag {
        return canonical_label(&rule.text).is_empty().then_some(Problem::Text);
    }
    if asks_words(rule.field) {
        return fold_for_match(&rule.text).is_empty().then_some(Problem::Text);
    }
    if op == Op::Never {
        return None;
    }
    let (min, max, _) = range_of(rule.field);
    let fits = |value: f64| is_integer(value) && value >= min && value <= max;
    if !fits(rule.value) {
        return Some(Problem::Value);
    }
    if op == Op::Between {
        if !fits(rule.to) {
            return Some(Problem::Value);
        }
        if rule.to < rule.value {
            return Some(Problem::Range);
        }
    }
    // Fewer than nought is nothing anything could be.
    (op == Op::Less && rule.value <= 0.).then_some(Problem::Value)
}

/// Whether [rule] can be asked (ruleProblem answering null).
fn can_ask(rule: &Rule) -> bool {
    rule_problem(rule).is_none()
}

/// A rule as the editor adds one: the field's first way of asking, and its starting number
/// (newRule).
pub fn new_rule(field: Field) -> Rule {
    let start = range_of(field).2;
    Rule { field, op: Some(ops_for(field)[0]), text: String::new(), value: start, to: start }
}

/// [rule] asking about [field] instead, keeping what was typed where the new field reads the same
/// thing: words stay words, and a number outside the new field's range goes back to where that
/// field starts (withField).
pub fn with_field(rule: &Rule, field: Field) -> Rule {
    if field == rule.field {
        return rule.clone();
    }
    let (min, max, start) = range_of(field);
    let fits = |value: f64| if is_integer(value) && value >= min && value <= max { value } else { start };
    let ops = ops_for(field);
    Rule {
        field,
        op: Some(rule.op.filter(|op| ops.contains(op)).unwrap_or(ops[0])),
        text: rule.text.clone(),
        value: fits(rule.value),
        to: fits(rule.to),
    }
}

/// Where a limit starts when it is turned on (LIMIT_START).
pub const LIMIT_START: usize = 50;

/// A number as JavaScript's JSON.stringify writes one: a whole one without a point, one that is
/// no number as null.
fn js_number(value: f64) -> String {
    if !value.is_finite() {
        "null".into()
    } else if is_integer(value) && value.abs() < 1e21 {
        format!("{}", value as i64)
    } else {
        serde_json::Number::from_f64(value).map_or_else(|| "null".into(), |number| number.to_string())
    }
}

/// The rules as they are kept in `playlists.rules` (writeSmartRules): to the letter the phone's,
/// its keys in its order, so that the two can tell from the words alone whether anything changed.
pub fn write_smart_rules(rules: &Rules) -> String {
    let text = |value: &str| serde_json::to_string(value).unwrap_or_default();
    let written: Vec<String> = rules
        .rules
        .iter()
        .map(|rule| {
            format!(
                "{{\"field\":{},\"op\":{},\"text\":{},\"value\":{},\"to\":{}}}",
                text(rule.field.key()),
                rule.op.map_or_else(|| "null".into(), |op| text(op.key())),
                text(trim_js(&rule.text)),
                js_number(rule.value),
                js_number(rule.to),
            )
        })
        .collect();
    format!(
        "{{\"v\":1,\"match\":{},\"rules\":[{}],\"limit\":{},\"order\":{}}}",
        text(if rules.every { "all" } else { "any" }),
        written.join(","),
        rules.limit.map_or_else(|| "null".into(), |limit| limit.to_string()),
        text(rules.order.key()),
    )
}

/// JavaScript's String.prototype.trim: its white space and line ends, the byte-order mark among
/// them and the next-line mark (U+0085) not, which Rust's white space has.
fn trim_js(text: &str) -> &str {
    text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// How many songs a limit may be.
pub const LIMIT_RANGE: (f64, f64) = (1., 10_000.);

/// The rules kept in `playlists.rules`, read back (readSmartRules): whatever is there taken as
/// far as it can be, a rule this version does not know or one that cannot be asked left out, a
/// missing or unknown order, match or limit the one a new list starts with; a list whose rules
/// were lost altogether is every song.
pub fn read_smart_rules(json: Option<&str>) -> Rules {
    let empty = empty_rules();
    let Some(raw) = json.filter(|json| !json.is_empty()).and_then(|json| serde_json::from_str::<Value>(json).ok()) else {
        return empty;
    };
    // An array is an object to JavaScript: read on, finding nothing in it.
    if !raw.is_object() && !raw.is_array() {
        return empty;
    }
    let mut rules = Vec::new();
    for item in raw.get("rules").and_then(Value::as_array).into_iter().flatten() {
        if !item.is_object() {
            continue;
        }
        let Some(field) = item.get("field").and_then(Value::as_str).and_then(|f| FIELDS.iter().find(|(k, _)| *k == f)) else {
            continue;
        };
        let field = field.1;
        let op = item.get("op").and_then(Value::as_str).and_then(|o| OPS.iter().find(|(k, _)| *k == o)).map(|(_, op)| *op);
        // A number is needed only where one is asked; elsewhere it is kept for the field the rule may be changed to.
        let start = if asks_words(field) || op == Some(Op::Never) { range_of(field).2 } else { f64::NAN };
        let value = item.get("value").and_then(Value::as_f64).unwrap_or(start);
        let rule = Rule {
            field,
            op,
            text: item.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            value,
            // A rule with no other end needs none, and is given its first.
            to: item.get("to").and_then(Value::as_f64).unwrap_or(value),
        };
        if can_ask(&rule) {
            rules.push(rule);
        }
    }
    let limit = raw
        .get("limit")
        .and_then(Value::as_f64)
        .filter(|&limit| is_integer(limit) && limit >= LIMIT_RANGE.0 && limit <= LIMIT_RANGE.1)
        .map(|limit| limit as usize);
    let order = raw.get("order").and_then(Value::as_str).and_then(|o| ORDERS.iter().find(|(k, _)| *k == o)).map(|(_, order)| *order);
    Rules {
        every: raw.get("match").and_then(Value::as_str) != Some("any"),
        rules,
        limit,
        order: order.unwrap_or(empty.order),
    }
}

/// Whether [track] meets [rule], which can be asked.
fn meets(track: &SmartTrack, rule: &Rule, stats: &Stats, now: i64) -> bool {
    match rule.field {
        Field::Tag => {
            let wanted = canonical_label(&rule.text);
            let has = track.tags.iter().any(|tag| canonical_label(tag) == wanted);
            if rule.op == Some(Op::Is) { has } else { !has }
        }
        Field::Artist => words(track.artist.as_deref(), rule),
        Field::AlbumArtist => words(track.album_artist.as_deref(), rule),
        Field::Album => words(track.album.as_deref(), rule),
        Field::Genre => words(track.genre.as_deref(), rule),
        Field::Title => words(Some(&track.title), rule),
        // A song that does not say its year, or how long it runs, is in no rule about either.
        Field::Year => track.year.is_some_and(|year| number(year as f64, rule, false)),
        Field::Length => track.duration_sec > 0. && number(track.duration_sec / 60., rule, true),
        Field::Plays => number(stats.plays.get(&track.id).copied().unwrap_or(0) as f64, rule, false),
        Field::Skips => number(stats.skips.get(&track.id).copied().unwrap_or(0) as f64, rule, false),
        // A song the library will not date was added at no time anybody can ask about.
        Field::Added => track.added_at.is_some_and(|at| age(at, rule, now)),
        Field::LastPlayed => {
            let last = stats.last_played.get(&track.id).copied();
            if rule.op == Some(Op::Never) {
                return last.is_none();
            }
            // Long ago is a play that long ago: a song never played is asked for with Never.
            last.is_some_and(|at| age(at, rule, now))
        }
    }
}

/// A name against the words of a rule, each folded as the app matches names: a song that names
/// nobody is not anybody, and so is in every `isNot` and `notContains`.
fn words(value: Option<&str>, rule: &Rule) -> bool {
    let have = value.map(fold_for_match).unwrap_or_default();
    let wanted = fold_for_match(&rule.text);
    match rule.op {
        Some(Op::Is) => !have.is_empty() && have == wanted,
        Some(Op::IsNot) => have != wanted,
        Some(Op::Contains) => !have.is_empty() && have.contains(&wanted),
        Some(Op::NotContains) => !(!have.is_empty() && have.contains(&wanted)),
        _ => false,
    }
}

/// A number against a rule's. [ends] counts a length in minutes as inside a `between` up to the
/// end of its last minute: between 3 and 4 minutes takes in a song of 4:30.
fn number(have: f64, rule: &Rule, ends: bool) -> bool {
    match rule.op {
        Some(Op::More) => have > rule.value,
        Some(Op::Less) => have < rule.value,
        Some(Op::Between) => have >= rule.value && if ends { have < rule.to + 1. } else { have <= rule.to },
        _ => false,
    }
}

fn age(at: i64, rule: &Rule, now: i64) -> bool {
    let since = now as f64 - rule.value * DAY_MS as f64;
    if rule.op == Some(Op::Within) { at as f64 >= since } else { (at as f64) < since }
}

fn meets_rules(track: &SmartTrack, asked: &[&Rule], every: bool, stats: &Stats, now: i64) -> bool {
    if asked.is_empty() {
        return true;
    }
    if every {
        asked.iter().all(|rule| meets(track, rule, stats, now))
    } else {
        asked.iter().any(|rule| meets(track, rule, stats, now))
    }
}

/// The songs among [tracks] that [rules] let in, as ids, in the list's order and as many as its
/// limit allows (smartListIds). A rule that cannot be asked asks nothing; with no rule left,
/// every song is in. [random] is the shuffle's coin, given so that a test can fix it.
pub fn smart_list_ids(
    tracks: &[SmartTrack],
    rules: &Rules,
    stats: &Stats,
    now: i64,
    random: &mut dyn FnMut() -> f64,
) -> Vec<String> {
    let asked: Vec<&Rule> = rules.rules.iter().filter(|rule| can_ask(rule)).collect();
    let found: Vec<&SmartTrack> = tracks.iter().filter(|track| meets_rules(track, &asked, rules.every, stats, now)).collect();
    let ids = in_order(found, rules.order, stats, random).into_iter().map(|track| track.id.clone());
    match rules.limit {
        Some(limit) => ids.take(limit).collect(),
        None => ids.collect(),
    }
}

/// How many songs [rules] let in, before any limit (smartListMatches): the count the editor of
/// the rules shows as they are written.
pub fn smart_list_matches(tracks: &[SmartTrack], rules: &Rules, stats: &Stats, now: i64) -> usize {
    let asked: Vec<&Rule> = rules.rules.iter().filter(|rule| can_ask(rule)).collect();
    tracks.iter().filter(|track| meets_rules(track, &asked, rules.every, stats, now)).count()
}

/// [items] in a new order of their own, each order as likely as any other (Fisher and Yates,
/// as the phone shuffles a list to be played and a smart list put in no order), with [random]'s
/// coin: from the last to the second, each changed with one of those before it or itself.
pub fn shuffle<T>(items: &mut [T], random: &mut dyn FnMut() -> f64) {
    for index in (1..items.len()).rev() {
        let swap = (random() * (index + 1) as f64).floor() as usize;
        items.swap(index, swap.min(index));
    }
}

/// A coin for [shuffle], different at every start: xorshift, seeded from the clock through the
/// standard library's own random hashing (no crate for one coin).
pub fn coin() -> impl FnMut() -> f64 {
    use std::hash::BuildHasher;
    let mut state = std::collections::hash_map::RandomState::new().hash_one(std::time::SystemTime::now()) | 1;
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// JavaScript's `<` on two strings: by their UTF-16 code units.
fn js_cmp(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// [tracks] in [order] (inOrder), ties broken by title in the library's alphabet and then by id,
/// so that a limit cuts the list in the same place every time.
fn in_order<'a>(
    mut tracks: Vec<&'a SmartTrack>,
    order: SmartOrder,
    stats: &Stats,
    random: &mut dyn FnMut() -> f64,
) -> Vec<&'a SmartTrack> {
    let keys: HashMap<&str, Vec<u32>> =
        tracks.iter().map(|track| (track.id.as_str(), rank_key(&canonical_label(&track.title)))).collect();
    let by_title = |a: &SmartTrack, b: &SmartTrack| keys[a.id.as_str()].cmp(&keys[b.id.as_str()]).then_with(|| js_cmp(&a.id, &b.id));
    let plays = |track: &SmartTrack| stats.plays.get(&track.id).copied().unwrap_or(0);
    match order {
        SmartOrder::Random => shuffle(&mut tracks, random),
        SmartOrder::MostPlayed => tracks.sort_by(|a, b| plays(b).cmp(&plays(a)).then_with(|| by_title(a, b))),
        SmartOrder::LeastPlayed => tracks.sort_by(|a, b| plays(a).cmp(&plays(b)).then_with(|| by_title(a, b))),
        // A song the library will not date stands after every dated one, whichever way round.
        SmartOrder::Newest | SmartOrder::Oldest => tracks.sort_by(|a, b| match (a.added_at, b.added_at) {
            (Some(one), Some(two)) => {
                let by_date = if order == SmartOrder::Newest { two.cmp(&one) } else { one.cmp(&two) };
                by_date.then_with(|| by_title(a, b))
            }
            (None, None) => by_title(a, b),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
        }),
        SmartOrder::Title => tracks.sort_by(|a, b| by_title(a, b)),
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(String::from)
    }

    fn pairs(value: &Value) -> HashMap<String, i64> {
        value.as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), pair[1].as_i64().unwrap())).collect()
    }

    /// A coin tossed as the phone's test tosses it: MINSTD from a seed.
    fn minstd(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = (state * 48271) % 2_147_483_647;
            state as f64 / 2_147_483_647.
        }
    }

    /// The phone's own reading of made-up rules, well and badly kept, and the songs each lets in
    /// from a made-up library and history (data/lists.json): every field and way of asking,
    /// all or any, the orders, a limit, the shuffle with a coin of its own.
    #[test]
    fn asks_as_the_phone_does() {
        let data: Value = serde_json::from_str(include_str!("../../data/lists.json")).unwrap();
        let smart = &data["smart"];
        let now = smart["now"].as_i64().unwrap();
        let library: Vec<SmartTrack> = smart["library"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| SmartTrack {
                id: t["id"].as_str().unwrap().into(),
                title: t["title"].as_str().unwrap().into(),
                artist: text(&t["artist"]),
                album: text(&t["album"]),
                album_artist: text(&t["albumArtist"]),
                genre: text(&t["genre"]),
                year: t["year"].as_i64(),
                tags: t["tags"].as_array().unwrap().iter().map(|tag| tag.as_str().unwrap().into()).collect(),
                added_at: t["addedAt"].as_i64(),
                duration_sec: t["durationSec"].as_f64().unwrap(),
            })
            .collect();
        let stats = Stats {
            plays: pairs(&smart["stats"]["plays"]),
            last_played: pairs(&smart["stats"]["lastPlayed"]),
            skips: pairs(&smart["stats"]["skips"]),
        };
        let seed = smart["seed"].as_u64().unwrap();
        for asked in smart["asked"].as_array().unwrap() {
            let json = asked["json"].as_str();
            let read = read_smart_rules(json);
            let phone = &asked["read"];
            assert_eq!(read.every, phone["match"] == "all", "{json:?}");
            assert_eq!(read.limit.map(|l| l as u64), phone["limit"].as_u64(), "{json:?}");
            let order = ORDERS.iter().find(|(_, o)| *o == read.order).unwrap().0;
            assert_eq!(order, phone["order"].as_str().unwrap(), "{json:?}");
            let rules: Vec<(&str, &str, String, f64, f64)> = read
                .rules
                .iter()
                .map(|r| {
                    let field = FIELDS.iter().find(|(_, f)| *f == r.field).unwrap().0;
                    let op = OPS.iter().find(|(_, o)| Some(*o) == r.op).unwrap().0;
                    (field, op, r.text.clone(), r.value, r.to)
                })
                .collect();
            let theirs: Vec<(&str, &str, String, f64, f64)> = phone["rules"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["field"].as_str().unwrap(),
                        r["op"].as_str().unwrap(),
                        r["text"].as_str().unwrap().to_string(),
                        r["value"].as_f64().unwrap(),
                        r["to"].as_f64().unwrap(),
                    )
                })
                .collect();
            assert_eq!(rules, theirs, "{json:?}");
            let ids = smart_list_ids(&library, &read, &stats, now, &mut minstd(seed));
            let wanted: Vec<String> = asked["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().into()).collect();
            assert_eq!(ids, wanted, "{json:?}");
            assert_eq!(smart_list_matches(&library, &read, &stats, now) as u64, asked["matches"].as_u64().unwrap(), "{json:?}");
        }
    }

    fn rule_of(value: &Value) -> Rule {
        Rule {
            field: FIELDS.iter().find(|(key, _)| *key == value["field"]).unwrap().1,
            op: OPS.iter().find(|(key, _)| *key == value["op"]).map(|(_, op)| *op),
            text: value["text"].as_str().unwrap().into(),
            value: value["value"].as_f64().unwrap(),
            to: value["to"].as_f64().unwrap(),
        }
    }

    /// The editor's side, held to the phone's own answers (data/lists.json `editor`): a rule as
    /// each field starts one, one changed to ask about every other field, why each cannot be
    /// asked yet, and rules written as `playlists.rules` keeps them, to the letter.
    #[test]
    fn edits_as_the_phone_does() {
        let data: Value = serde_json::from_str(include_str!("../../data/lists.json")).unwrap();
        let editor = &data["editor"];
        assert_eq!(LIMIT_START as u64, editor["limitStart"].as_u64().unwrap());
        for (fresh, (_, field)) in editor["fresh"].as_array().unwrap().iter().zip(FIELDS) {
            assert_eq!(new_rule(field), rule_of(fresh));
        }
        for case in editor["changed"].as_array().unwrap() {
            let field = FIELDS.iter().find(|(key, _)| *key == case[1]).unwrap().1;
            assert_eq!(with_field(&rule_of(&case[0]), field), rule_of(&case[2]), "{case}");
        }
        for case in editor["problems"].as_array().unwrap() {
            assert_eq!(rule_problem(&rule_of(&case[0])).map(Problem::key), case[1].as_str(), "{case}");
        }
        for case in editor["written"].as_array().unwrap() {
            let rules = &case[0];
            let made = Rules {
                every: rules["match"] == "all",
                rules: rules["rules"].as_array().unwrap().iter().map(rule_of).collect(),
                limit: rules["limit"].as_u64().map(|limit| limit as usize),
                order: ORDERS.iter().find(|(key, _)| *key == rules["order"]).unwrap().1,
            };
            assert_eq!(write_smart_rules(&made), case[1].as_str().unwrap());
            // And read back as it was written, but for what reading leaves out.
            let back = read_smart_rules(Some(&write_smart_rules(&made)));
            assert_eq!((back.every, back.limit, back.order), (made.every, made.limit, made.order));
        }
    }
}

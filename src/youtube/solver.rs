//! YouTube's player script read as the phone's yt-dlp reads it, to unscramble a stream's
//! address: its signature (`s`, put back as `sp`) and its `n`, which YouTube slows a stream to a
//! trickle and then refuses without. yt-dlp hands the player script, as data, to its own solver
//! (yt-dlp/ejs 0.8.0, `lib.min.js` with meriyah and astring and `core.min.js`), run in QuickJS on
//! the phone; here in QuickJS too, through rquickjs, with the same two files kept in the repo
//! beside this one (`solver/`, as yt-dlp 2026.10.26 carries them: the hashes its `_info.py`
//! allows). Nothing is run but them; the player script is only read by them.
//!
//! As yt-dlp: the player's address from YouTube's iframe API, its `signatureTimestamp` from the
//! script, a signature solved once for a string of its length to get the order its letters are
//! put in (`sigfuncs`), every `n` of an answer solved at once. The script is kept on the disk by
//! the player's id, and what the solver made of it (its "preprocessed" player) beside it, so that
//! a player seen once is not parsed again: the phone's note of half a minute of a whole core for
//! each song without its cache.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use regex::Regex;
use serde_json::{Value, json};

use super::failure::{Failure, Trouble};

const LIB: &str = include_str!("solver/lib.min.js");
const CORE: &str = include_str!("solver/core.min.js");
const CONSOLE: &str = "globalThis.console = { log() {}, info() {}, warn() {}, error() {}, debug() {}, trace() {} };";

/// The player's variants, by yt-dlp's names for them (_PLAYER_JS_VARIANT_MAP): its `main`, which
/// it asks for first, and the TV's own, the script the client whose streams these are runs. The
/// solver yt-dlp carries refuses some players' main script whole (its preprocessing leaves out
/// the calls that set their classes up, and the script then fails as it starts: 05692067),
/// and yt-dlp then has only the clients that need no script; the TV's is taken apart by it.
const VARIANTS: [(&str, &str); 2] = [("main", "player_ias.vflset/en_US/base.js"), ("tv", "tv-player-ias.vflset/tv-player-ias.js")];

/// A player as it is used: its id, the variant of its script, its signature timestamp, and who
/// asks for its script.
#[derive(Clone)]
pub struct Player {
    pub id: String,
    pub variant: &'static str,
    pub sts: u32,
    agent: ureq::Agent,
}

/// What is kept between songs, by the player's id and variant: the orders of signatures, by
/// their length.
static SIG_ORDERS: LazyLock<Mutex<HashMap<(String, usize), Vec<usize>>>> = LazyLock::new(Mutex::default);

impl Player {
    fn key(&self) -> String {
        format!("{}-{}", self.id, self.variant)
    }
}

/// Where it is noted that the solver refused a player's variant, not to be tried again.
fn refused_note(id: &str, variant: &str) -> PathBuf {
    folder().join(format!("{id}-{variant}.refused"))
}

fn folder() -> PathBuf {
    crate::places::library_cache().parent().map_or_else(|| PathBuf::from("youtube-player"), |cache| cache.join("youtube-player"))
}

fn failed(why: impl std::fmt::Display) -> Trouble {
    Trouble::with(Failure::Outdated, format!("the player script: {why}"))
}

/// The player in use now, by YouTube's iframe API (yt-dlp's _download_player_url), in the first
/// variant the solver has not refused, its script kept by its id, fetched where it is not.
pub fn current(agent: &ureq::Agent) -> Result<Player, Trouble> {
    let api = agent.get("https://www.youtube.com/iframe_api").call().map_err(|_| Trouble::from(Failure::Network))?;
    let api = api.into_string().map_err(|_| Trouble::from(Failure::Network))?;
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"player\\?/([0-9a-fA-F]{8})\\?/").unwrap());
    let id = ID.captures(&api).map(|found| found[1].to_string()).ok_or_else(|| failed("no player in the iframe API"))?;
    let variant = VARIANTS.iter().map(|(name, _)| *name).find(|name| !refused_note(&id, name).exists()).unwrap_or("tv");
    in_variant(agent, &id, variant)
}

fn in_variant(agent: &ureq::Agent, id: &str, variant: &'static str) -> Result<Player, Trouble> {
    let code = script(agent, id, variant)?;
    static STS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:signatureTimestamp|sts)\s*:\s*(?P<sts>[0-9]{5})").unwrap());
    let sts = STS.captures(&code).and_then(|found| found["sts"].parse().ok()).ok_or_else(|| failed("no signature timestamp"))?;
    Ok(Player { id: id.to_string(), variant, sts, agent: agent.clone() })
}

/// The player script [id] in [variant], from the disk or from YouTube.
fn script(agent: &ureq::Agent, id: &str, variant: &str) -> Result<String, Trouble> {
    let kept = folder().join(format!("{id}-{variant}.js"));
    if let Ok(code) = std::fs::read_to_string(&kept) {
        return Ok(code);
    }
    let path = VARIANTS.iter().find(|(name, _)| *name == variant).map_or(VARIANTS[0].1, |(_, path)| path);
    let address = format!("https://www.youtube.com/s/player/{id}/{path}");
    let code = agent.get(&address).call().map_err(|_| Trouble::from(Failure::Network))?.into_string().map_err(|_| Trouble::from(Failure::Network))?;
    let _ = std::fs::create_dir_all(folder());
    let _ = crate::places::write_whole(&kept, &code);
    Ok(code)
}

/// Runs the solver over [requests] (`{type: "n"|"sig", challenges: [...]}`) for [player]: from
/// what it made of the player before where that is kept, else from the script itself, keeping
/// what it makes of it; where it refuses the player's main script, from the TV's, which [player]
/// then is. Answers each request's `{challenge: answer}`.
fn solve(player: &mut Player, requests: Value) -> Result<Vec<HashMap<String, String>>, Trouble> {
    match solve_in(player, &requests) {
        Err(refused) if player.variant == "main" => {
            eprintln!("youtube: the solver refused player {} ({refused}); its TV script is taken", player.id);
            let _ = std::fs::write(refused_note(&player.id, "main"), refused.english());
            *player = in_variant(&player.agent.clone(), &player.id, "tv")?;
            solve_in(player, &requests)
        }
        answered => answered,
    }
}

fn solve_in(player: &Player, requests: &Value) -> Result<Vec<HashMap<String, String>>, Trouble> {
    let preprocessed_file = folder().join(format!("{}.preprocessed.js", player.key()));
    let input = match std::fs::read_to_string(&preprocessed_file) {
        Ok(preprocessed) => json!({"type": "preprocessed", "preprocessed_player": preprocessed, "requests": requests}),
        Err(_) => {
            let code = std::fs::read_to_string(folder().join(format!("{}.js", player.key()))).map_err(failed)?;
            json!({"type": "player", "player": code, "requests": requests, "output_preprocessed": true})
        }
    };
    let output = run(&input)?;
    if output.get("type").and_then(Value::as_str) == Some("error") {
        return Err(failed(output.get("error").and_then(Value::as_str).unwrap_or("the solver failed")));
    }
    if let Some(preprocessed) = output.get("preprocessed_player").and_then(Value::as_str) {
        let _ = crate::places::write_whole(&preprocessed_file, preprocessed);
    }
    let responses = output.get("responses").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(responses
        .iter()
        .map(|response| {
            response
                .get("data")
                .and_then(Value::as_object)
                .map(|data| data.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
                .unwrap_or_default()
        })
        .collect())
}

/// The solver, as yt-dlp hands it to QuickJS: its library put in the global scope, its core,
/// and its answer to [input] as JSON.
pub fn run(input: &Value) -> Result<Value, Trouble> {
    // The `console` QuickJS's own program gives every script, which the player's code calls and
    // the bare engine has not: what it says goes nowhere, as the phone's goes to no one.
    let source = format!("{CONSOLE}\n{LIB}\nObject.assign(globalThis, lib);\n{CORE}\nJSON.stringify(jsc({input}));");
    // Its own thread, with room for meriyah's descent through a player of millions of characters.
    let outcome = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || -> Result<String, String> {
            let runtime = rquickjs::Runtime::new().map_err(|e| e.to_string())?;
            runtime.set_max_stack_size(200 << 20);
            let context = rquickjs::Context::full(&runtime).map_err(|e| e.to_string())?;
            context.with(|ctx| match ctx.eval::<String, _>(source) {
                Ok(text) => Ok(text),
                Err(error) => Err(format!("{error}: {:?}", ctx.catch())),
            })
        })
        .map_err(failed)?
        .join()
        .map_err(|_| failed("the solver stopped"))?;
    let text = outcome.map_err(failed)?;
    serde_json::from_str(&text).map_err(failed)
}

/// The order a signature of [length] letters is put in, as the solver unscrambles a string of
/// that many different letters (yt-dlp's `sigfuncs`).
fn sig_order(player: &mut Player, length: usize) -> Result<Vec<usize>, Trouble> {
    if let Some(order) = SIG_ORDERS.lock().unwrap_or_else(|p| p.into_inner()).get(&(player.key(), length)) {
        return Ok(order.clone());
    }
    let challenge: String = (0..length as u32).filter_map(char::from_u32).collect();
    let answers = solve(player, json!([{ "type": "sig", "challenges": [challenge] }]))?;
    let answer = answers.first().and_then(|found| found.get(&challenge)).ok_or_else(|| failed("no signature"))?;
    let order: Vec<usize> = answer.chars().map(|c| c as usize).collect();
    SIG_ORDERS.lock().unwrap_or_else(|p| p.into_inner()).insert((player.key(), length), order.clone());
    Ok(order)
}

/// A scrambled signature put in order (solve_sig).
fn unscramble(signature: &str, order: &[usize]) -> Option<String> {
    let letters: Vec<char> = signature.chars().collect();
    order.iter().map(|at| letters.get(*at).copied()).collect()
}

/// Every stream address of [formats] made whole: its signature put back where it came
/// scrambled, its `n` solved; all the `n` of them asked of the solver at once.
pub fn unlock(player: &mut Player, formats: &mut [Value]) -> Result<(), Trouble> {
    let mut ns: Vec<String> = Vec::new();
    for format in formats.iter_mut() {
        if format.get("url").is_none()
            && let Some(cipher) = format.get("signatureCipher").and_then(Value::as_str).map(str::to_string)
        {
            let parts: HashMap<String, String> = url::form_urlencoded::parse(cipher.as_bytes()).into_owned().collect();
            let (Some(address), Some(scrambled)) = (parts.get("url"), parts.get("s")) else { continue };
            let order = sig_order(player, scrambled.chars().count())?;
            let Some(signature) = unscramble(scrambled, &order) else { continue };
            let mut whole = url::Url::parse(address).map_err(failed)?;
            whole.query_pairs_mut().append_pair(parts.get("sp").map_or("signature", String::as_str), &signature);
            format["url"] = Value::String(whole.to_string());
        }
        if let Some(n) = format.get("url").and_then(Value::as_str).and_then(n_of)
            && !ns.contains(&n)
        {
            ns.push(n);
        }
    }
    if ns.is_empty() {
        return Ok(());
    }
    let answers = solve(player, json!([{ "type": "n", "challenges": ns }]))?;
    let solved = answers.into_iter().next().unwrap_or_default();
    for format in formats.iter_mut() {
        let Some(address) = format.get("url").and_then(Value::as_str).map(str::to_string) else { continue };
        let Some(n) = n_of(&address) else { continue };
        let Some(answer) = solved.get(&n) else {
            // Left out, as yt-dlp leaves a format whose n it could not solve.
            format.as_object_mut().map(|map| map.remove("url"));
            continue;
        };
        let mut whole = url::Url::parse(&address).map_err(failed)?;
        let pairs: Vec<(String, String)> =
            whole.query_pairs().map(|(k, v)| (k.to_string(), if k == "n" { answer.clone() } else { v.into_owned() })).collect();
        whole.query_pairs_mut().clear().extend_pairs(pairs);
        format["url"] = Value::String(whole.to_string());
    }
    Ok(())
}

fn n_of(address: &str) -> Option<String> {
    url::Url::parse(address).ok()?.query_pairs().find(|(k, _)| k == "n").map(|(_, v)| v.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The solver kept is the one yt-dlp 2026.10.26 allows (its SHA3-512 in `_info.py`, here
    /// the files' SHA-256 as they were copied from it).
    #[test]
    fn the_solver_is_yt_dlps() {
        let hex = |text: &str| ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(LIB.contains("SPDX-License-Identifier: Unlicense") && CORE.contains("SPDX-License-Identifier: Unlicense"));
        assert_eq!(hex(LIB), "c55987fe697e5b9ee18830163f7af85327e9bb5c3e674b969d38c8d205eaa577");
        assert_eq!(hex(CORE), "18da6ce0758b416e7ae645084f4f8801f9f9d59d6c477c05eaa0ff94ebd8cc00");
    }

    /// QuickJS runs the solver: given a script that is no player, it parses it and says so.
    #[test]
    fn quickjs_runs_the_solver() {
        let refused = run(&json!({"type": "player", "player": "var x = 1;", "requests": [], "output_preprocessed": false})).unwrap_err();
        assert!(refused.detail.as_deref().is_some_and(|said| said.contains("unexpected structure")), "{refused:?}");
    }

    #[test]
    fn a_signature_is_put_in_its_order() {
        assert_eq!(unscramble("abcd", &[3, 0, 2]), Some("dac".into()));
        assert_eq!(unscramble("ab", &[5]), None);
    }

    /// A player script kept from YouTube (JUKEBOX_PLAYER_JS) taken apart offline: a signature's
    /// order and an `n`, as a download asks for them. `cargo test --release -- --ignored a_kept_player`.
    #[test]
    #[ignore]
    fn a_kept_player_is_solved() {
        let path = std::env::var("JUKEBOX_PLAYER_JS").expect("JUKEBOX_PLAYER_JS");
        let code = std::fs::read_to_string(path).unwrap();
        let started = std::time::Instant::now();
        let challenge: String = (0..100u32).filter_map(char::from_u32).collect();
        let answer = run(&json!({"type": "player", "player": code, "output_preprocessed": true,
            "requests": [{"type": "n", "challenges": ["ZdXlP3t9nQ0wQw"]}, {"type": "sig", "challenges": [challenge]}]}));
        match &answer {
            Ok(answer) => eprintln!("solved in {:.1} s: {}", started.elapsed().as_secs_f64(), answer["responses"]),
            Err(trouble) => eprintln!("{trouble:?}"),
        }
        let answer = answer.unwrap();
        // What the solver made of the player, solved from again, answers the same.
        let started = std::time::Instant::now();
        let again = run(&json!({"type": "preprocessed", "preprocessed_player": answer["preprocessed_player"],
            "requests": [{"type": "n", "challenges": ["ZdXlP3t9nQ0wQw"]}, {"type": "sig", "challenges": [challenge]}]})).unwrap();
        eprintln!("again in {:.1} s", started.elapsed().as_secs_f64());
        assert_eq!(again["responses"], answer["responses"]);
    }}

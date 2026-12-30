//! The translating itself, as the phone's BergamotTranslator does it: Mozilla's Firefox
//! Translations models, every one with English on one side, so a language into itself takes
//! none, either end English one, anything else two through English (`hops`). The phone runs
//! them in Foxlet (Bergamot, Marian in C++); here fxtranslate, a port of the same engine to Rust
//! that reads the same models. Models are found in Mozilla's catalogue (Remote Settings), fetched
//! from its CDN through src/web.rs the first time a pair is asked for, checked against the
//! catalogue's hash and kept beside the database (`translation-models`, as the phone keeps them
//! out of its backup). Nothing is held between songs: the engines are made for a translation
//! and let go after it, so the app carries no model while no words are being translated.

use std::io::{Read, SeekFrom};
use std::sync::Mutex;

use fxtranslate::cache::{Cache, ModelFiles, ensure_model};
use fxtranslate::engine::Engine;
use fxtranslate::fetch::{DownloadOutcome, Fetch, FetchError, Sink};
use fxtranslate::remote::{Record, parse_records, pick, records_url};
use fxtranslate::shortlist::Shortlist;

use crate::{places, web};

/// The language every model has on one side (PIVOT).
const PIVOT: &str = "en";

/// The models it takes from [source] to [target], in order (BergamotTranslator.hops).
pub fn hops(source: &str, target: &str) -> Vec<(String, String)> {
    if source == target {
        Vec::new()
    } else if source == PIVOT || target == PIVOT {
        vec![(source.into(), target.into())]
    } else {
        vec![(source.into(), PIVOT.into()), (PIVOT.into(), target.into())]
    }
}

/// What can translate lines: the models here, or in a test, a stand-in.
pub trait Translator {
    /// Whether there is a model for every hop from [source] to [target] (isPairSupportedAsync).
    fn pair_supported(&self, source: &str, target: &str) -> bool;
    /// [lines] from [source] into [target], one for one (translateLinesAsync); an error in words.
    fn translate_lines(&self, lines: &[String], source: &str, target: &str) -> Result<Vec<String>, String>;
}

/// The catalogue, asked once a run and kept: which pairs have models changes with Mozilla's
/// releases, not from one song to the next. None where it could not be had; then only models
/// already here are used.
static RECORDS: Mutex<Option<Vec<Record>>> = Mutex::new(None);

fn records() -> Option<Vec<Record>> {
    let mut kept = RECORDS.lock().unwrap_or_else(|p| p.into_inner());
    if kept.is_none() {
        match Web.get(&records_url()).and_then(|body| parse_records(&String::from_utf8_lossy(&body))) {
            Ok(found) => *kept = Some(found),
            Err(error) => eprintln!("translation: the models' catalogue could not be had ({error})"),
        }
    }
    kept.clone()
}

/// The models as the app has them: Mozilla's catalogue, and the ones already fetched.
pub struct Models;

impl Models {
    fn cache() -> Cache {
        Cache::with_root(places::translation_models())
    }

    /// The files for one hop: fetched where the catalogue has them and they are not here yet,
    /// or as they are here where the catalogue cannot be asked.
    fn files(from: &str, into: &str) -> Result<ModelFiles, String> {
        let cache = Models::cache();
        match records() {
            Some(records) => ensure_model(&Web, &cache, &records, from, into),
            None => cache.cached_model(from, into).ok_or_else(|| format!("no model for {from}-{into} here, and none to be had")),
        }
    }

    fn engine(files: &ModelFiles) -> Result<Engine, String> {
        let engine = Engine::load_mmapped(&files.model, &files.src_vocab, &files.trg_vocab)?;
        // The catalogue's short list of likely words, as Firefox reads it: the same words, sooner.
        Ok(match files.lex.as_ref().and_then(|lex| Shortlist::load(lex).ok()) {
            Some(shortlist) => engine.with_shortlist(shortlist),
            None => engine,
        })
    }
}

impl Translator for Models {
    fn pair_supported(&self, source: &str, target: &str) -> bool {
        let hops = hops(source, target);
        match records() {
            Some(records) => hops.iter().all(|(from, into)| pick(&records, "model", from, into).is_some()),
            None => hops.iter().all(|(from, into)| Models::cache().cached_model(from, into).is_some()),
        }
    }

    /// Blank lines are the silences between verses, passed over rather than translated, so that
    /// the gap is still there to keep the two columns in step (BergamotTranslator.translate).
    fn translate_lines(&self, lines: &[String], source: &str, target: &str) -> Result<Vec<String>, String> {
        if source == target {
            return Ok(lines.to_vec());
        }
        let spoken: Vec<&str> = lines.iter().map(String::as_str).filter(|line| !line.trim().is_empty()).collect();
        if spoken.is_empty() {
            return Ok(lines.to_vec());
        }
        // Each hop's files first, fetched if they are not here: a model that cannot be had
        // fails before any is read.
        let files: Vec<ModelFiles> = hops(source, target).iter().map(|(from, into)| Models::files(from, into)).collect::<Result<_, _>>()?;
        let mut said: Vec<String> = spoken.iter().map(|line| line.to_string()).collect();
        for files in &files {
            let engine = Models::engine(files)?;
            let asked: Vec<&str> = said.iter().map(String::as_str).collect();
            said = engine.translate_batch(&asked);
        }
        if said.len() != spoken.len() {
            return Ok(Vec::new());
        }
        let mut spare = said.into_iter();
        Ok(lines.iter().map(|line| if line.trim().is_empty() { line.clone() } else { spare.next().unwrap_or_default() }).collect())
    }
}

/// fxtranslate's way of fetching, through src/web.rs: the catalogue as a small answer, a model
/// as a large one read as it comes.
struct Web;

/// The catalogue is a few hundred kilobytes; more than this is no catalogue.
const MOST_CATALOGUE: u64 = 32 * 1024 * 1024;

impl Fetch for Web {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        web::get_bytes(url, MOST_CATALOGUE).map_err(|failure| format!("{url}: {failure:?}"))
    }

    fn get_to(
        &self,
        url: &str,
        range_from: u64,
        sink: &mut dyn Sink,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadOutcome, FetchError> {
        let failed = |failure: web::Failure| FetchError {
            message: format!("{url}: {failure:?}"),
            retryable: matches!(failure, web::Failure::Unreachable | web::Failure::Refused(429 | 500..=599)),
        };
        let mut large = web::get_large(url, range_from).map_err(failed)?;
        let base = if large.partial { range_from } else { 0 };
        sink.seek(SeekFrom::Start(base)).map_err(|error| FetchError { message: error.to_string(), retryable: false })?;
        let mut done = base;
        let mut buffer = vec![0u8; 64 * 1024];
        on_progress(done, large.total);
        loop {
            let read = large.body.read(&mut buffer).map_err(|_| failed(web::Failure::Unreachable))?;
            if read == 0 {
                break;
            }
            sink.write_all(&buffer[..read]).map_err(|error| FetchError { message: error.to_string(), retryable: false })?;
            done += read as u64;
            on_progress(done, large.total);
        }
        Ok(DownloadOutcome { resumed: large.partial, total: large.total })
    }
}

/// Where the models are kept, for a test to look.
#[cfg(any(test, feature = "testing"))]
pub fn kept_in() -> std::path::PathBuf {
    places::translation_models()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hops_go_through_english_only_between_two_others() {
        assert!(hops("tr", "tr").is_empty());
        assert_eq!(hops("en", "tr"), vec![("en".into(), "tr".into())]);
        assert_eq!(hops("tr", "en"), vec![("tr".into(), "en".into())]);
        assert_eq!(hops("ja", "tr"), vec![("ja".into(), "en".into()), ("en".into(), "tr".into())]);
    }

    /// What a downloaded model is unpacked by (patches/fxtranslate-ruzstd.patch): a file made by
    /// zstd itself comes out as it went in, and one cut short is refused.
    #[test]
    fn unpacks_what_zstd_packed() {
        #[rustfmt::skip]
        let packed = [0x28, 0xb5, 0x2f, 0xfd, 0x04, 0x68, 0x55, 0x00, 0x00, 0x20, 0x6c, 0x61, 0x20, 0x6c, 0x01, 0x00, 0x36, 0x8e, 0x08, 0x90, 0x7f, 0x5b, 0xf2u8];
        assert_eq!(fxtranslate::cache::zstd_decode(&packed).unwrap(), b"la la la la la la la la la la la la");
        assert!(fxtranslate::cache::zstd_decode(&packed[..packed.len() / 2]).is_err());
    }

    /// Asks Mozilla's catalogue and fetches the Turkish-to-English model (some 20 MB) into a
    /// folder of the test's own, then translates two lines and a silence between them:
    /// `JUKEBOX_DATA_DIR=<folder> cargo test --release -- --ignored translates_with_mozillas_models`.
    #[test]
    #[ignore = "the network and a release build: cargo test --release -- --ignored"]
    fn translates_with_mozillas_models() {
        assert!(std::env::var_os("JUKEBOX_DATA_DIR").is_some(), "a folder of the test's own");
        let lines: Vec<String> = ["Kalbim senin için atıyor", "", "Seni burada bekliyorum"].map(String::from).to_vec();
        assert!(Models.pair_supported("tr", "en"));
        let said = Models.translate_lines(&lines, "tr", "en").unwrap();
        eprintln!("{said:?} (models in {})", kept_in().display());
        assert_eq!(said.len(), 3);
        assert_eq!(said[1], "");
        assert!(said[0].to_lowercase().contains("heart"));
    }
}

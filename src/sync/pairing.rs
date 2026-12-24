//! Pairing a phone (docs/sync-protocol.md §3.1): the QR's text, the code typed in its place, and
//! the pair waiting to be used, for five minutes and one pairing, dropped after three failed
//! key confirmations.

use std::time::{Duration, Instant};

use super::crypto::{self, Key};

/// How long a pair of QR and code stays good.
pub const VALID: Duration = Duration::from_secs(5 * 60);
/// How many failed key confirmations a pair stands before both are dropped and new ones shown.
pub const ATTEMPTS: u32 = 3;
/// Crockford's base32 alphabet, which the code is written in (no I, L, O or U).
pub const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const QR_HEAD: &str = "jukebox-pair:1?";

/// What a pairing QR says.
#[derive(Debug, Clone, PartialEq)]
pub struct Qr {
    pub id: String,
    pub name: String,
    /// `addr:port`, an IPv6 address in brackets.
    pub addresses: Vec<String>,
    pub secret: Vec<u8>,
}

impl Qr {
    /// The QR's text: the name as encodeURIComponent writes it, the addresses as they are.
    pub fn text(&self) -> String {
        format!(
            "{QR_HEAD}id={}&name={}&a={}&s={}",
            self.id,
            crate::web::encode(&self.name),
            self.addresses.join(","),
            crypto::b64(&self.secret)
        )
    }

    /// A QR's text read back; None for anything that is not one, or lacks the id or secret.
    pub fn read(text: &str) -> Option<Qr> {
        let query = text.strip_prefix(QR_HEAD)?;
        let mut qr = Qr { id: String::new(), name: String::new(), addresses: Vec::new(), secret: Vec::new() };
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=')?;
            let value = percent_encoding::percent_decode_str(value).decode_utf8().ok()?.into_owned();
            match key {
                "id" => qr.id = value,
                "name" => qr.name = value,
                "a" => qr.addresses = value.split(',').filter(|a| !a.is_empty()).map(str::to_string).collect(),
                "s" => qr.secret = crypto::from_b64(&value)?,
                _ => {}
            }
        }
        (!qr.id.is_empty() && !qr.secret.is_empty()).then_some(qr)
    }
}

/// A new typed code's ten characters (each a byte's last five bits: 256 is 32 eights, so every
/// character is as likely).
pub fn new_code() -> String {
    let bytes: [u8; 10] = crypto::random_bytes();
    bytes.iter().map(|b| CROCKFORD[usize::from(b & 31)] as char).collect()
}

/// The code as shown: one block of ten, no dash (easier to type as it stands).
pub fn shown(code: &str) -> String {
    code.to_string()
}

/// What was typed, read as the code's secret: case and the dash do not matter, spaces are
/// dropped, O is read as 0 and I or L as 1. None unless ten of the alphabet's characters remain.
pub fn read_typed(typed: &str) -> Option<Vec<u8>> {
    let read: Vec<u8> = typed
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .map(|c| c as u8)
        .collect();
    (read.len() == 10 && read.iter().all(|b| CROCKFORD.contains(b))).then_some(read)
}

/// The QR and the code shown together, either of which pairs one phone.
pub struct Pending {
    pub qr_secret: [u8; 32],
    pub code: String,
    made: Instant,
    failed: u32,
}

/// Which secret a greeting's pair tag meant.
pub struct Meant {
    pub key: Key,
}

impl Pending {
    pub fn new() -> Pending {
        Pending { qr_secret: crypto::random_bytes(), code: new_code(), made: Instant::now(), failed: 0 }
    }

    /// Whether the five minutes have gone by.
    pub fn expired(&self) -> bool {
        self.made.elapsed() >= VALID
    }

    /// How long it has left.
    pub fn left(&self) -> Duration {
        VALID.saturating_sub(self.made.elapsed())
    }

    /// The pair key the greeting's [tag] means, if it is this pair's QR's or code's.
    pub fn meant(&self, tag: &str) -> Option<Meant> {
        if self.expired() {
            return None;
        }
        [self.qr_secret.as_slice(), self.code.as_bytes()]
            .into_iter()
            .find(|secret| crypto::pair_tag(secret) == tag)
            .map(|secret| Meant { key: crypto::pair_key(secret) })
    }

    /// A key confirmation that failed against this pair; true once it has had its three and
    /// must be dropped.
    pub fn failed(&mut self) -> bool {
        self.failed += 1;
        self.failed >= ATTEMPTS
    }
}

impl Default for Pending {
    fn default() -> Self {
        Pending::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::vectors;

    /// The vectors' QR is read to its parts and written back to the letter.
    #[test]
    fn reads_and_writes_the_vectors_qr() {
        let crypto = &vectors()["crypto"];
        let text = crypto["qr"].as_str().unwrap();
        let qr = Qr::read(text).unwrap();
        assert_eq!(qr.id, "22222222-2222-4222-8222-222222222222");
        assert_eq!(qr.name, "Kayra\u{2019}s desktop");
        assert_eq!(qr.addresses, ["192.168.0.10:47123", "[fe80::1]:47123"]);
        assert_eq!(crypto::b64(&qr.secret), crypto["secret_b64"]);
        assert_eq!(qr.text(), text);
        assert_eq!(Qr::read("jukebox-pair:2?id=x&s=AA"), None);
        assert_eq!(Qr::read("jukebox-pair:1?name=x"), None);
    }

    /// The typed code: every way of typing it reads as its secret, which keys as the vectors
    /// say; the letters read alike are read alike.
    #[test]
    fn reads_the_vectors_typed_code() {
        let typed = &vectors()["crypto"]["typed"];
        let secret = typed["secret_ascii"].as_str().unwrap().as_bytes();
        assert_eq!(read_typed(typed["shown"].as_str().unwrap()).unwrap(), secret);
        assert_eq!(shown(typed["secret_ascii"].as_str().unwrap()), typed["shown"]);
        for way in typed["typed_as"].as_array().unwrap() {
            assert_eq!(read_typed(way.as_str().unwrap()).unwrap(), secret, "{way}");
        }
        assert_eq!(crypto::hex(&crypto::pair_key(secret)), typed["K_hex"]);
        assert_eq!(crypto::pair_tag(secret), typed["pair_tag"]);
        for (said, read) in typed["read_alike"].as_object().unwrap() {
            assert_eq!(read_typed(said).unwrap(), read.as_str().unwrap().as_bytes());
        }
        assert_eq!(read_typed("7K3QX-M9P2"), None);
        assert_eq!(read_typed("7K3QX-M9P2U"), None, "U is not in the alphabet");
    }

    /// A new pair's code is ten of the alphabet's characters, read back as itself; either
    /// secret's tag finds it, a stranger's does not; the third failure drops it.
    #[test]
    fn a_pair_is_found_by_either_tag_and_dropped_after_three_failures() {
        let mut pending = Pending::new();
        assert_eq!(read_typed(&shown(&pending.code)).unwrap(), pending.code.as_bytes());
        let by_qr = pending.meant(&crypto::pair_tag(&pending.qr_secret)).unwrap();
        assert_eq!(by_qr.key, crypto::pair_key(&pending.qr_secret));
        let by_code = pending.meant(&crypto::pair_tag(pending.code.as_bytes())).unwrap();
        assert_eq!(by_code.key, crypto::pair_key(pending.code.as_bytes()));
        assert!(pending.meant("0000000000000000").is_none());
        assert!(!pending.failed());
        assert!(!pending.failed());
        assert!(pending.failed());
    }
}

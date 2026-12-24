//! The sync channel's keys and frames (docs/sync-protocol.md §3): the pair key from the QR's or
//! the typed code's secret, the session keys from it and both sides' nonces, and the frames,
//! ChaCha20-Poly1305 with a counter for a nonce. All of it ring's, which the app carries already
//! for its TLS and its SHA-256 names (§4: what is in the tree first).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hkdf};

/// The most a frame may hold: 1 MiB of plaintext and the tag (§1).
pub const MOST_FRAME: usize = 1_048_576 + TAG;
/// Poly1305's tag at the end of every sealed frame.
pub const TAG: usize = 16;

/// A key of 32 bytes: the pair key, or one direction's session key.
pub type Key = [u8; 32];

/// How many bytes HKDF is asked for (ring asks it as a key's type).
struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

/// HKDF-SHA256 to 32 bytes. An empty salt is HMAC's key of nothing, which is the RFC's salt of
/// zeros, as Python's `cryptography` and Android's own read an absent one.
pub fn hkdf(ikm: &[u8], salt: &[u8], info: &str) -> Key {
    let pseudo = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(ikm);
    let info = [info.as_bytes()];
    let made = pseudo.expand(&info, Length(32)).expect("32 bytes is within HKDF's reach");
    let mut key = [0; 32];
    made.fill(&mut key).expect("filled to its length");
    key
}

/// The pair key both sides keep, never the secret (§3.1).
pub fn pair_key(secret: &[u8]) -> Key {
    hkdf(secret, &[], "jukebox pair v1")
}

/// Which pending pairing a greeting means: the first 8 bytes of SHA-256(secret), in hex (§3.2).
pub fn pair_tag(secret: &[u8]) -> String {
    hex(&digest::digest(&digest::SHA256, secret).as_ref()[..8])
}

/// The two session keys, client to server and server to client (§3.3).
pub fn session_keys(pair: &Key, client: &[u8], server: &[u8]) -> (Key, Key) {
    let salt = [client, server].concat();
    (hkdf(pair, &salt, "jukebox c2s v1"), hkdf(pair, &salt, "jukebox s2c v1"))
}

/// One direction of the channel: its key and the count of frames gone that way, which is the
/// nonce (4 zero bytes, then the counter big-endian). A key lives one connection, so no counter
/// is used twice under it; a frame that does not open ends the connection, so a frame repeated,
/// dropped or put out of order cannot pass (the replay rule).
pub struct Way {
    key: LessSafeKey,
    counter: u64,
}

/// What did not open: a frame tampered with, repeated, out of order or under another key.
#[derive(Debug, PartialEq)]
pub struct Unopened;

impl Way {
    pub fn new(key: &Key) -> Way {
        Way { key: LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("32 bytes")), counter: 0 }
    }

    fn nonce(&mut self) -> Nonce {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.counter.to_be_bytes());
        self.counter += 1;
        Nonce::assume_unique_for_key(nonce)
    }

    /// A whole frame for [plain]: its 4 length bytes, which are also the AAD, then the sealed
    /// bytes and the tag.
    pub fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let length = ((plain.len() + TAG) as u32).to_be_bytes();
        let mut sealed = plain.to_vec();
        let nonce = self.nonce();
        self.key.seal_in_place_append_tag(nonce, Aad::from(length), &mut sealed).expect("a frame within the limit seals");
        [length.as_slice(), &sealed].concat()
    }

    /// The plaintext of the sealed bytes of a frame whose length bytes were [length].
    pub fn open(&mut self, length: [u8; 4], sealed: &[u8]) -> Result<Vec<u8>, Unopened> {
        let mut bytes = sealed.to_vec();
        let nonce = self.nonce();
        let plain = self.key.open_in_place(nonce, Aad::from(length), &mut bytes).map_err(|_| Unopened)?;
        Ok(plain.to_vec())
    }
}

/// [n] bytes from the system's own source of randomness.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

/// A random UUIDv4, as device ids and sids are (§3.1, §4).
pub fn uuid() -> String {
    let mut b: [u8; 16] = random_bytes();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn from_b64(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// A file's bytes as they travel in `chunk` (§8.2): standard base64, padded (RFC 4648 §4).
pub fn data_b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A `chunk`'s bytes read back whichever alphabet they came in, padded or not: the desktop sent
/// the URL-safe one at first, and the phone failed on its first '_'.
pub fn from_data_b64(text: &str) -> Option<Vec<u8>> {
    let standard: String = text.trim_end_matches('=').chars().map(|c| match c {
        '-' => '+',
        '_' => '/',
        c => c,
    }).collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(standard).ok()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

/// SHA-256 in hex: the fingerprint's tail, a picture's name.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, bytes).as_ref())
}

#[cfg(test)]
mod data_tests {
    use super::*;

    /// A chunk's bytes go as standard base64 and come back in either alphabet, padded or not.
    #[test]
    fn a_chunk_reads_back_in_either_alphabet() {
        let bytes: Vec<u8> = (0..=255).collect();
        let sent = data_b64(&bytes);
        assert!(sent.contains('+') || sent.contains('/'), "the standard alphabet");
        assert!(sent.ends_with('=') || sent.len() % 4 == 0);
        assert_eq!(from_data_b64(&sent).unwrap(), bytes);
        assert_eq!(from_data_b64(&URL_SAFE_NO_PAD.encode(&bytes)).unwrap(), bytes);
        assert_eq!(from_data_b64(&base64::engine::general_purpose::URL_SAFE.encode(&bytes)).unwrap(), bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::vectors;

    fn key(text: &str) -> Key {
        from_hex(text).unwrap().try_into().unwrap()
    }

    /// The pair key, its tag and both session keys from the vectors' secret and nonces.
    #[test]
    fn derives_the_vectors_keys() {
        let crypto = &vectors()["crypto"];
        let secret = from_b64(crypto["secret_b64"].as_str().unwrap()).unwrap();
        assert_eq!(secret, (0..32).collect::<Vec<u8>>());
        let pair = pair_key(&secret);
        assert_eq!(hex(&pair), crypto["K_hex"]);
        assert_eq!(pair_tag(&secret), crypto["pair_tag"]);
        let client = from_b64(crypto["n_client_b64"].as_str().unwrap()).unwrap();
        let server = from_b64(crypto["n_server_b64"].as_str().unwrap()).unwrap();
        let (cs, sc) = session_keys(&pair, &client, &server);
        assert_eq!(hex(&cs), crypto["k_cs_hex"]);
        assert_eq!(hex(&sc), crypto["k_sc_hex"]);
    }

    /// Every vector frame is sealed to the byte and opens to its plaintext, in its counter's
    /// turn; out of turn, or with a byte changed, it does not open.
    #[test]
    fn seals_and_opens_the_vectors_frames() {
        let crypto = &vectors()["crypto"];
        for (way, key_name) in [("frames_cs", "k_cs_hex"), ("frames_sc", "k_sc_hex")] {
            let k = key(crypto[key_name].as_str().unwrap());
            let (mut sealing, mut opening) = (Way::new(&k), Way::new(&k));
            for frame in crypto[way].as_array().unwrap() {
                assert_eq!(sealing.counter, frame["counter"].as_u64().unwrap());
                let plain = frame["plain"].as_str().unwrap();
                let made = sealing.seal(plain.as_bytes());
                assert_eq!(hex(&made), frame["frame_hex"], "{way} {}", frame["counter"]);
                let opened = opening.open(made[..4].try_into().unwrap(), &made[4..]).unwrap();
                assert_eq!(opened, plain.as_bytes());
            }
        }
        let k = key(crypto["k_cs_hex"].as_str().unwrap());
        let frames = crypto["frames_cs"].as_array().unwrap();
        let second = from_hex(frames[1]["frame_hex"].as_str().unwrap()).unwrap();
        // The second frame first: its counter is not this one's.
        assert_eq!(Way::new(&k).open(second[..4].try_into().unwrap(), &second[4..]), Err(Unopened));
        // The first, replayed after itself.
        let first = from_hex(frames[0]["frame_hex"].as_str().unwrap()).unwrap();
        let mut opening = Way::new(&k);
        opening.open(first[..4].try_into().unwrap(), &first[4..]).unwrap();
        assert_eq!(opening.open(first[..4].try_into().unwrap(), &first[4..]), Err(Unopened));
        // A byte changed, and a length that is not the one sealed under.
        let mut changed = first.clone();
        changed[10] ^= 1;
        assert_eq!(Way::new(&k).open(changed[..4].try_into().unwrap(), &changed[4..]), Err(Unopened));
        assert_eq!(Way::new(&k).open([0, 0, 0, 0x80], &first[4..]), Err(Unopened));
    }

    #[test]
    fn makes_version_four_uuids() {
        let id = uuid();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(uuid(), id);
    }
}

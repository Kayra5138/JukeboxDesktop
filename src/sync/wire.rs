//! Frames on the connection (docs/sync-protocol.md §1): a 4-byte big-endian length, then that
//! many bytes; in clear for the greeting, sealed after it. Each frame's plaintext is one JSON
//! object.

use std::io::{self, Read, Write};

use serde_json::Value;

use super::crypto::{MOST_FRAME, Way};

/// The most a greeting may be: a `hi` is a few hundred bytes.
pub const MOST_HI: usize = 4096;

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_string())
}

/// One frame's length bytes and body; a length over [most] ends the connection (§10).
pub fn read_frame(from: &mut impl Read, most: usize) -> io::Result<([u8; 4], Vec<u8>)> {
    let mut length = [0; 4];
    from.read_exact(&mut length)?;
    let size = u32::from_be_bytes(length) as usize;
    if size > most {
        return Err(refused("a frame too big"));
    }
    let mut body = vec![0; size];
    from.read_exact(&mut body)?;
    Ok((length, body))
}

/// A greeting, in clear.
pub fn write_plain(to: &mut impl Write, said: &Value) -> io::Result<()> {
    let body = said.to_string().into_bytes();
    to.write_all(&[(body.len() as u32).to_be_bytes().as_slice(), &body].concat())?;
    to.flush()
}

pub fn read_plain(from: &mut impl Read) -> io::Result<Value> {
    let (_, body) = read_frame(from, MOST_HI)?;
    serde_json::from_slice(&body).map_err(|_| refused("a greeting that is not JSON"))
}

/// A sealed frame of [said]; one too big to send is refused here rather than by the other end.
pub fn write_sealed(to: &mut impl Write, way: &mut Way, said: &Value) -> io::Result<()> {
    let body = said.to_string().into_bytes();
    if body.len() + super::crypto::TAG > MOST_FRAME {
        return Err(refused("a frame too big to send"));
    }
    to.write_all(&way.seal(&body))?;
    to.flush()
}

/// What a sealed frame said: Ok(None) for one that opens but is not a JSON object (answered
/// with `bad` and skipped, §10); an error for one that does not open, which ends the
/// connection.
pub fn read_sealed(from: &mut impl Read, way: &mut Way) -> io::Result<Option<Value>> {
    let (length, body) = read_frame(from, MOST_FRAME)?;
    let plain = way.open(length, &body).map_err(|_| refused("a frame that does not open"))?;
    Ok(serde_json::from_slice::<Value>(&plain).ok().filter(Value::is_object))
}

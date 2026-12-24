//! This device and the devices paired with it, kept in the data folder (`sync.json`) rather than
//! in the shared database: a backup or a copy of the database carries neither the device's id,
//! which is made once per install, nor the pair keys.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::log::Vector;

/// A device paired with this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// The pair key K, in hex.
    pub key: String,
    pub paired_at: i64,
    /// When the last catching up ended with both sides even.
    #[serde(default)]
    pub last_sync: Option<i64>,
    /// Where it last reached this device from.
    #[serde(default)]
    pub address: Option<String>,
    /// What it has acknowledged holding: the log is compacted below it.
    #[serde(default)]
    pub acked: Vector,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// This device's id, a UUIDv4 made once.
    pub id: String,
    #[serde(default)]
    pub peers: Vec<Peer>,
}

impl Kept {
    /// What is kept at [path], made (with a new id) where nothing is, or what is there does not
    /// read: a device whose file is lost is a new device, which its peers must pair again.
    pub fn read(path: &Path) -> Kept {
        if let Some(kept) = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Kept>(&text).ok()) {
            return kept;
        }
        let kept = Kept { id: super::crypto::uuid(), peers: Vec::new() };
        if let Err(error) = kept.write(path) {
            eprintln!("the sync's device file could not be written: {error}");
        }
        kept
    }

    /// Kept whole, readable by its owner only (it holds the pair keys).
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        crate::places::write_whole(path, &serde_json::to_string_pretty(self).expect("kept writes"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    pub fn peer(&self, id: &str) -> Option<&Peer> {
        self.peers.iter().find(|peer| peer.id == id)
    }

    pub fn peer_mut(&mut self, id: &str) -> Option<&mut Peer> {
        self.peers.iter_mut().find(|peer| peer.id == id)
    }

    /// What every paired device has acknowledged: the least of their vectors, nothing of a
    /// device one of them has not acknowledged at all.
    pub fn acked_by_all(&self) -> Vector {
        let Some((first, rest)) = self.peers.split_first() else { return Vector::new() };
        first
            .acked
            .iter()
            .filter_map(|(device, seq)| {
                rest.iter().try_fold(*seq, |least, peer| peer.acked.get(device).map(|s| least.min(*s))).map(|least| (device.clone(), least))
            })
            .collect()
    }
}

/// This computer's name, as the phone lists it: its host name.
pub fn computer_name() -> String {
    let named = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    named.unwrap_or_else(|| "Jukebox Desktop".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id is made once and read back; a lost file is a new device.
    #[test]
    fn the_id_is_made_once() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sync.json");
        let made = Kept::read(&path);
        assert_eq!(Kept::read(&path).id, made.id);
        std::fs::remove_file(&path).unwrap();
        assert_ne!(Kept::read(&path).id, made.id);
    }

    #[test]
    fn what_all_have_acknowledged() {
        let peer = |acked: &[(&str, i64)]| Peer { acked: acked.iter().map(|(d, s)| (d.to_string(), *s)).collect(), ..Peer::default() };
        let kept = Kept { id: "me".into(), peers: vec![peer(&[("me", 5), ("x", 2)]), peer(&[("me", 3)])] };
        assert_eq!(kept.acked_by_all(), Vector::from([("me".into(), 3)]));
    }
}

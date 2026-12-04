//! Surnames the user recorded, to corroborate that a record is theirs.
//!
//! The scope amendment of 2026-12-04 permits this and sets five conditions. Two of them
//! live here: a connection is never stored in the clear, and the name the user typed is
//! never retained, so this module can tell you that a surname matched and can never tell
//! you which.
//!
//! The honest limit: a Czech surname has far too little entropy for a hash to hide it
//! from anyone willing to run a dictionary. The protection that counts is the store's
//! encryption. The hash is here so that a store opened for one purpose does not hand
//! over a list of the user's family as a side effect, and so that two stores cannot be
//! compared for shared connections.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Connections {
    /// Random per store, so a hash cannot be checked against a precomputed table and
    /// two users' stores cannot be compared.
    #[serde(default)]
    pub salt: String,
    /// Salted hashes of folded surname roots. No order, no names, no count of uses.
    #[serde(default)]
    pub hashes: Vec<String>,
}

impl Connections {
    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    /// Generates the salt on first use. Not a cryptographic RNG: the salt only has to be
    /// unpredictable enough that a precomputed table is useless, and the project has no
    /// RNG dependency.
    fn ensure_salt(&mut self) {
        if !self.salt.is_empty() {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let addr = &self.hashes as *const _ as usize as u128;
        self.salt = hex(Sha256::digest(format!("{now}:{addr}").as_bytes()).as_slice());
    }

    /// Records a root. Returns false when it was already there, so adding twice is not
    /// an error and the count stays honest.
    pub fn add_root(&mut self, root: &str) -> bool {
        self.ensure_salt();
        let digest = self.hash_root(root);
        if self.hashes.contains(&digest) {
            return false;
        }
        self.hashes.push(digest);
        true
    }

    pub fn contains_root(&self, root: &str) -> bool {
        if self.salt.is_empty() {
            return false;
        }
        self.hashes.contains(&self.hash_root(root))
    }

    pub fn forget_all(&mut self) -> usize {
        let n = self.hashes.len();
        self.hashes.clear();
        // The salt goes too: keeping it would let a later addition be compared with the
        // hashes someone already copied.
        self.salt.clear();
        n
    }

    fn hash_root(&self, root: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.salt.as_bytes());
        hasher.update(b":");
        hasher.update(root.as_bytes());
        hex(hasher.finalize().as_slice())
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_root_matches_and_is_not_recoverable() {
        let mut c = Connections::default();
        assert!(c.add_root("novak"));
        assert!(!c.add_root("novak"));
        assert!(c.contains_root("novak"));
        assert!(!c.contains_root("dvorak"));

        let stored = serde_json::to_string(&c).unwrap();
        assert!(!stored.contains("novak"), "{stored}");
    }

    #[test]
    fn two_stores_cannot_be_compared() {
        let mut a = Connections::default();
        let mut b = Connections::default();
        a.add_root("novak");
        b.add_root("novak");
        assert_ne!(
            a.hashes[0], b.hashes[0],
            "the same root hashed the same in two stores"
        );
    }

    #[test]
    fn forgetting_drops_the_salt_as_well() {
        let mut c = Connections::default();
        c.add_root("novak");
        assert_eq!(c.forget_all(), 1);
        assert!(c.salt.is_empty());
        assert!(!c.contains_root("novak"));
    }
}

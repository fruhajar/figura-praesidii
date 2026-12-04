//! What a scan actually read.
//!
//! A controller can take a page down and deny it ever said anything, and the ÚOOÚ
//! complaint form asks for copies of the correspondence. The preserved copy is the cache
//! entry the user already asked for; this adds the hash, the size and the time, so a
//! claim can be tied to specific bytes.
//!
//! Local only. No third-party archive is ever contacted, because the URL of a page about
//! the user is itself an identifier, and handing it to an archive is the same disclosure
//! the online tier is forbidden from making.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// One body a scan consumed: a fetched page, a page served from the cache, or a dump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The URL, or the dump's path.
    pub source: String,
    pub sha256: String,
    pub bytes: u64,
    /// ISO date of the run that read it.
    pub observed: String,
    /// Where the preserved copy sits, when there is one.
    pub path: Option<PathBuf>,
}

impl Evidence {
    pub fn of(source: &str, body: &[u8], observed: &str, path: Option<PathBuf>) -> Self {
        Self {
            source: source.to_string(),
            sha256: sha256_hex(body),
            bytes: body.len() as u64,
            observed: observed.to_string(),
            path,
        }
    }

    /// Twelve hex characters are enough to find the row by eye; the manifest holds the
    /// rest for a complaint to quote.
    pub fn short_hash(&self) -> &str {
        &self.sha256[..12.min(self.sha256.len())]
    }

    fn to_json_line(&self) -> String {
        let path = match &self.path {
            Some(p) => format!("\"{}\"", escape(&p.display().to_string())),
            None => "null".to_string(),
        };
        format!(
            "{{\"source\":\"{}\",\"sha256\":\"{}\",\"bytes\":{},\"observed\":\"{}\",\"path\":{}}}",
            escape(&self.source),
            self.sha256,
            self.bytes,
            escape(&self.observed),
            path
        )
    }
}

/// Streamed, because a court-year dump must not be read into memory just to be hashed.
pub fn sha256_file(path: &Path) -> std::io::Result<(String, u64)> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total += read as u64;
    }
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize() {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok((out, total))
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Append-only, so a later run cannot quietly rewrite what an earlier one recorded.
/// A repeated row is itself a fact: the same page, read again on another date.
pub fn append(dir: &Path, evidence: &Evidence) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(manifest_path(dir))?;
    writeln!(file, "{}", evidence.to_json_line())
}

pub fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("evidence.jsonl")
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published vectors, because a hash nobody else can reproduce is worthless as
    /// evidence.
    #[test]
    fn sha256_matches_the_published_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_row_is_one_line_of_valid_json_even_with_quotes_in_the_url() {
        let e = Evidence::of(
            "https://x.test/a?q=\"quoted\"",
            b"body",
            "2026-12-04",
            Some(PathBuf::from("/tmp/c/x.html")),
        );
        let line = e.to_json_line();
        assert!(!line.contains('\n'));
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["bytes"], 4);
        assert_eq!(parsed["source"], "https://x.test/a?q=\"quoted\"");
        assert_eq!(parsed["sha256"], sha256_hex(b"body"));
    }

    #[test]
    fn a_streamed_file_hashes_the_same_as_its_bytes() {
        let dir = std::env::temp_dir().join("fp-evidence-file");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("body.xml");
        let body = "x".repeat(200_000);
        std::fs::write(&path, &body).unwrap();

        let (hash, bytes) = sha256_file(&path).unwrap();
        assert_eq!(hash, sha256_hex(body.as_bytes()));
        assert_eq!(bytes, 200_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appending_never_rewrites_what_is_there() {
        let dir = std::env::temp_dir().join("fp-evidence-append");
        let _ = std::fs::remove_dir_all(&dir);
        for n in 0..3 {
            append(
                &dir,
                &Evidence::of("https://x.test/a", b"body", "2026-12-04", None),
            )
            .unwrap();
            let text = std::fs::read_to_string(manifest_path(&dir)).unwrap();
            assert_eq!(text.lines().count(), n + 1);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

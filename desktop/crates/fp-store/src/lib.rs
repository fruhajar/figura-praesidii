//! Where findings are kept between runs, encrypted.
//!
//! The report is a dossier on whoever ran the tool: everything a stranger would have to
//! assemble by hand, assembled. Keeping it is useful, because a controller's answer
//! arrives weeks after the request and the exposure has to be comparable over time, but
//! it is only safe to keep encrypted.
//!
//! The file is an [age](https://age-encryption.org) document under a passphrase, so the
//! user can open their own store with the `age` CLI and is not locked into this binary.
//! The contents are plain records rather than engine types: the stored shape should not
//! churn every time the correlator does.

use std::fs;
use std::path::{Path, PathBuf};

use age::secrecy::SecretString;
use serde::{Deserialize, Serialize};

pub mod connections;
pub mod date;

/// Bumped when the stored shape changes incompatibly, so an old store is refused with a
/// reason rather than deserialised into something half-right.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Contents {
    pub format: u32,
    pub runs: Vec<Run>,
    /// Arrives with a default rather than a format bump, so a store written before
    /// tracking existed still opens.
    #[serde(default)]
    pub requests: Vec<TrackedRequest>,
    /// Surnames the user recorded, as salted hashes. Never names.
    #[serde(default)]
    pub connections: connections::Connections,
}

/// One drafted request and its statutory clock. The tool never sends anything, so
/// sending is a step the user records.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedRequest {
    /// The letter's filename stem, so the file on disk and the row here share a name.
    pub id: String,
    pub source_id: String,
    pub kind: String,
    #[serde(default)]
    pub recipient: Option<String>,
    #[serde(default)]
    pub locator: Option<String>,
    pub drafted: String,
    #[serde(default)]
    pub sent: Option<String>,
    /// Art. 12(3): one month from sending.
    #[serde(default)]
    pub due: Option<String>,
    /// Extensible by two further months, recorded beside the first rather than
    /// replacing it, because the extension is only valid if the controller says so
    /// inside the first month.
    #[serde(default)]
    pub extended_due: Option<String>,
    #[serde(default)]
    pub answered: Option<String>,
    #[serde(default)]
    pub outcome: Option<String>,
}

/// Computed from the dates on read, never stored: a stored status goes stale the moment
/// the clock passes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Drafted,
    Waiting,
    Overdue,
    Answered,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Drafted => "drafted",
            Self::Waiting => "waiting",
            Self::Overdue => "overdue",
            Self::Answered => "answered",
        }
    }
}

impl TrackedRequest {
    pub fn status(&self, today: &str) -> Status {
        if self.answered.is_some() {
            return Status::Answered;
        }
        match (&self.sent, &self.due) {
            (Some(_), Some(due)) if due.as_str() < today => Status::Overdue,
            (Some(_), _) => Status::Waiting,
            _ => Status::Drafted,
        }
    }

    /// Sets the sending date and both deadlines from it.
    pub fn mark_sent(&mut self, on: &str) -> Result<(), String> {
        let due = date::add_days(on, 30).ok_or_else(|| format!("not a date: {on}"))?;
        let extended = date::add_days(on, 90).ok_or_else(|| format!("not a date: {on}"))?;
        self.sent = Some(on.to_string());
        self.due = Some(due);
        self.extended_due = Some(extended);
        Ok(())
    }
}

/// One scan. The unit of comparison and the unit of forgetting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    /// ISO date of the run.
    pub observed: String,
    #[serde(default)]
    pub locality: Option<String>,
    #[serde(default)]
    pub tool_version: String,
    pub findings: Vec<Finding>,
    /// Records that carried the user's name but contradicted them. Counted, never kept:
    /// they belong to other people.
    pub ruled_out: usize,
    pub dismissed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub source_id: String,
    pub source_title: String,
    pub source_kind: String,
    pub record_id: String,
    #[serde(default)]
    pub locator: Option<String>,
    /// "yours" or "possibly yours", as the report puts it.
    pub verdict: String,
    pub bits: f64,
    /// The route the finding admits, so an old run still says what to do about it.
    pub remedy: String,
    #[serde(default)]
    pub evidence_sha256: Option<String>,
    /// What the source published, as it published it.
    pub published: Vec<Published>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Published {
    pub kind: String,
    pub value: String,
}

#[derive(Debug)]
pub enum Error {
    /// Includes a wrong passphrase, which must never read as an empty store.
    Unreadable {
        path: PathBuf,
        why: String,
    },
    Io {
        path: PathBuf,
        why: String,
    },
    Format {
        path: PathBuf,
        found: u32,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { path, why } => {
                write!(
                    f,
                    "{}: cannot be read: {why}. Wrong passphrase?",
                    path.display()
                )
            }
            Self::Io { path, why } => write!(f, "{}: {why}", path.display()),
            Self::Format { path, found } => write!(
                f,
                "{}: written by a different version of the store format ({found}, this \
                 build reads {FORMAT})",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

pub struct Store {
    path: PathBuf,
    passphrase: SecretString,
    contents: Contents,
}

/// Written by hand rather than derived: a passphrase must not be printable, not even
/// into a debug line in someone's terminal scrollback.
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .field("runs", &self.contents.runs.len())
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Opens an existing store, or starts an empty one. A file that exists but cannot be
    /// decrypted is an error: reading it as empty would invite a user to overwrite their
    /// own evidence.
    pub fn open(path: &Path, passphrase: &str) -> Result<Self, Error> {
        let passphrase = SecretString::from(passphrase.to_string());
        if !path.exists() {
            return Ok(Self {
                path: path.to_path_buf(),
                passphrase,
                contents: Contents {
                    format: FORMAT,
                    ..Default::default()
                },
            });
        }
        let raw = fs::read(path).map_err(|e| Error::Io {
            path: path.to_path_buf(),
            why: e.to_string(),
        })?;
        let plain =
            age::decrypt(&age::scrypt::Identity::new(passphrase.clone()), &raw).map_err(|e| {
                Error::Unreadable {
                    path: path.to_path_buf(),
                    why: e.to_string(),
                }
            })?;
        let contents: Contents = serde_json::from_slice(&plain).map_err(|e| Error::Unreadable {
            path: path.to_path_buf(),
            why: e.to_string(),
        })?;
        if contents.format != FORMAT {
            return Err(Error::Format {
                path: path.to_path_buf(),
                found: contents.format,
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            passphrase,
            contents,
        })
    }

    pub fn runs(&self) -> &[Run] {
        &self.contents.runs
    }

    pub fn append(&mut self, run: Run) {
        self.contents.runs.push(run);
    }

    pub fn requests(&self) -> &[TrackedRequest] {
        &self.contents.requests
    }

    /// Records a draft, or leaves an existing row alone: re-running `fp requests` must
    /// not reset a clock the user has already started.
    pub fn track(&mut self, request: TrackedRequest) -> bool {
        if self.contents.requests.iter().any(|r| r.id == request.id) {
            return false;
        }
        self.contents.requests.push(request);
        true
    }

    pub fn connections(&self) -> &connections::Connections {
        &self.contents.connections
    }

    pub fn connections_mut(&mut self) -> &mut connections::Connections {
        &mut self.contents.connections
    }

    pub fn request_mut(&mut self, id: &str) -> Option<&mut TrackedRequest> {
        self.contents.requests.iter_mut().find(|r| r.id == id)
    }

    /// Returns how many runs went.
    pub fn forget_all(&mut self) -> usize {
        let n = self.contents.runs.len();
        self.contents.runs.clear();
        n
    }

    pub fn forget_run(&mut self, id: &str) -> usize {
        let before = self.contents.runs.len();
        self.contents.runs.retain(|r| r.id != id);
        before - self.contents.runs.len()
    }

    /// Explicit, never a sweep on open: silently deleting the user's own evidence would
    /// be invisible exactly when it mattered.
    pub fn forget_before(&mut self, iso_date: &str) -> usize {
        let before = self.contents.runs.len();
        self.contents
            .runs
            .retain(|r| r.observed.as_str() >= iso_date);
        before - self.contents.runs.len()
    }

    pub fn save(&self) -> Result<(), Error> {
        let plain = serde_json::to_vec(&self.contents).map_err(|e| Error::Io {
            path: self.path.clone(),
            why: e.to_string(),
        })?;
        let sealed = age::encrypt(
            &age::scrypt::Recipient::new(self.passphrase.clone()),
            &plain,
        )
        .map_err(|e| Error::Io {
            path: self.path.clone(),
            why: e.to_string(),
        })?;
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| Error::Io {
                    path: parent.to_path_buf(),
                    why: e.to_string(),
                })?;
            }
        }
        fs::write(&self.path, sealed).map_err(|e| Error::Io {
            path: self.path.clone(),
            why: e.to_string(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The passphrase, from a file rather than an argument or the environment, which would
/// put it in the process table.
pub fn passphrase_from_file(path: &Path) -> Result<String, Error> {
    let text = fs::read_to_string(path).map_err(|e| Error::Io {
        path: path.to_path_buf(),
        why: e.to_string(),
    })?;
    let line = text.lines().next().unwrap_or("").trim().to_string();
    if line.is_empty() {
        return Err(Error::Io {
            path: path.to_path_buf(),
            why: "the passphrase file is empty".into(),
        });
    }
    Ok(line)
}

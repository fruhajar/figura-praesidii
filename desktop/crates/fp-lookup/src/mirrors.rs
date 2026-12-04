//! The mirror registry: commercial sites that republish a register, as loadable data.
//!
//! The register's own entry is immovable, so the mirrors are where an erasure request
//! actually bites. None ship with the tool: an entry names a company and asserts that it
//! republishes register data for its own ends, which is a claim the person sending the
//! letter should be the one to make.

use std::fs;
use std::path::Path;

use fp_core::{Controller, SourceKind};
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, ExtractSpec, QuerySpec, SourceEntry};

/// One file in the registry. The `query` and `extract` blocks are the catalog's own
/// shapes, so a mirror is read exactly like any other scraped source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorEntry {
    /// The site, which doubles as the source id: one host is one controller.
    pub host: String,
    pub title: String,
    /// The register it republishes. Naming it is what makes the objection concrete.
    #[serde(default)]
    pub copies_from: Option<String>,
    /// The site's own removal form, where it has one.
    #[serde(default)]
    pub opt_out_url: Option<String>,
    #[serde(default)]
    pub controller: Option<Controller>,
    /// Has a human read the live page? Unverified is the default and is reported.
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub notes: Option<String>,
    pub query: QuerySpec,
    pub extract: ExtractSpec,
}

impl MirrorEntry {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The kind is forced rather than read: the registry is for mirrors by definition,
    /// and a file must not be able to claim a legal route it is not entitled to.
    pub fn into_source(self) -> SourceEntry {
        let notes = match (self.notes, self.opt_out_url) {
            (Some(n), Some(url)) => Some(format!("{n} Opt-out form: {url}")),
            (None, Some(url)) => Some(format!("Opt-out form: {url}")),
            (notes, None) => notes,
        };
        SourceEntry {
            id: self.host,
            title: self.title,
            kind: SourceKind::CommercialMirror,
            verified: self.verified,
            enabled: true,
            query: Some(self.query),
            dump: None,
            extract: self.extract,
            controller: self.controller,
            copies_from: self.copies_from,
            notes,
        }
    }
}

/// Every `*.json` in a directory, in filename order. A directory with no entries is not
/// an error: an empty registry is the shipped state.
pub fn load_dir(dir: &Path) -> Result<Vec<SourceEntry>, String> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();

    let mut sources = Vec::new();
    for path in paths {
        sources.push(MirrorEntry::load(&path)?.into_source());
    }
    Ok(sources)
}

/// Adds a registry to a catalog. A clash names both sides rather than overwriting: a
/// registry file silently shadowing a shipped register would change which legal route a
/// finding gets.
pub fn merge_into(catalog: &mut Catalog, dir: &Path) -> Result<usize, String> {
    let sources = load_dir(dir)?;
    for source in &sources {
        if catalog.get(&source.id).is_some() {
            return Err(format!(
                "{}: id {:?} already exists in the catalog; rename the entry or remove the \
                 catalog source",
                dir.display(),
                source.id
            ));
        }
    }
    let added = sources.len();
    catalog.sources.extend(sources);
    Ok(added)
}

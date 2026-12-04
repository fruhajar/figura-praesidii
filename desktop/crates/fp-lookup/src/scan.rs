//! The pipeline: query each source in the user's locality, extract records, decide
//! which ones are the user's, and attach the route for getting each removed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fp_core::{Identity, Protection, Record, Source, name::surname_root, protection_for};
use fp_correlate::{Linkage, Verdict};

use crate::catalog::{Catalog, SourceEntry};
use crate::evidence::{self, Evidence};
use crate::fetch::{FetchError, Fetcher};
use crate::query::Query;
use crate::xml;

#[derive(Debug)]
pub struct Finding {
    pub source: Source,
    /// False means the URL template or the labels behind this finding are unchecked.
    pub verified: bool,
    pub record: Record,
    pub linkage: Linkage,
    pub protection: Protection,
    /// The bytes this finding rests on: hash, size and when they were read.
    pub evidence: Option<Evidence>,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Only `Match` and `Possible`, strongest first.
    pub findings: Vec<Finding>,
    /// Records ruled out as another person. Counted, never kept: holding a stranger's
    /// record would be the exact harm this tool exists to undo.
    pub excluded: usize,
    /// Seen, too little in common to report.
    pub dismissed: usize,
    pub skipped: Vec<String>,
    pub errors: Vec<(String, String)>,
    pub unverified: Vec<String>,
    pub requests: u32,
    /// Person records read out of a bulk dump, before the surname block.
    pub dump_seen: usize,
    /// Dropped by the surname block, so never held at all.
    pub dump_blocked: usize,
    /// Sources whose dump hit a limit, where an absent finding proves nothing.
    pub truncated: Vec<String>,
    /// Where the manifest was appended, for the report to name.
    pub evidence_manifest: Option<PathBuf>,
}

/// Everything a scan needs besides the identity and the catalog.
pub struct ScanOptions<'a> {
    pub locality: Option<&'a str>,
    /// ISO date the run happened on.
    pub observed: &'a str,
    /// Bulk open-data files the user has downloaded.
    pub dumps: &'a [PathBuf],
    /// Where to append the evidence manifest. Only ever the cache directory, because
    /// that is the one place the user asked for writing.
    pub evidence_dir: Option<&'a Path>,
    /// Asks whether a surname root is one the user recorded. `None` is the default and
    /// means corroboration is off: it is opt-in at both ends.
    pub corroborates: Option<&'a dyn Fn(&str) -> bool>,
}

pub fn scan(
    id: &Identity,
    catalog: &Catalog,
    fetcher: &mut dyn Fetcher,
    opts: &ScanOptions<'_>,
) -> Report {
    let queries = Query::from_identity(id, opts.locality);
    let observed = opts.observed;
    let mut report = Report::default();

    for entry in catalog.sources.iter().filter(|e| e.enabled) {
        if !entry.verified {
            report.unverified.push(entry.id.clone());
        }
        if entry.dump.is_some() {
            read_dumps(entry, opts, observed, id, &mut report);
            continue;
        }
        // One URL per source, however many names produced it: an IČO lookup is the
        // same request for every name the user asserted.
        let mut seen = HashSet::new();
        let urls: Vec<String> = queries
            .iter()
            .flat_map(|query| entry.urls_for(query))
            .filter(|url| seen.insert(url.clone()))
            .collect();

        if urls.is_empty() {
            report
                .skipped
                .push(format!("{}: nothing to ask it for this identity", entry.id));
            continue;
        }
        for url in urls {
            match fetcher.get(&url, entry.min_interval_ms()) {
                Ok(body) => {
                    let evidence = record(
                        opts.evidence_dir,
                        &url,
                        body.as_bytes(),
                        observed,
                        &mut report,
                    );
                    collect(entry, &body, &url, observed, id, &mut report, evidence);
                }
                Err(FetchError::Budget) => {
                    report
                        .errors
                        .push((entry.id.clone(), FetchError::Budget.to_string()));
                    break;
                }
                Err(e) => report.errors.push((entry.id.clone(), e.to_string())),
            }
        }
    }

    report.findings.sort_by(|a, b| {
        rank(a.linkage.verdict)
            .cmp(&rank(b.linkage.verdict))
            .then(b.linkage.bits.total_cmp(&a.linkage.bits))
    });
    report.requests = fetcher.requests();
    report
}

/// A dump is read from disk, never fetched: the files are bulk open data the user
/// downloads once, which is also why there is no rate limit to respect here.
fn read_dumps(
    entry: &SourceEntry,
    opts: &ScanOptions<'_>,
    observed: &str,
    id: &Identity,
    report: &mut Report,
) {
    let dumps = opts.dumps;
    let evidence_dir = opts.evidence_dir;
    if dumps.is_empty() {
        let hint = entry.dump_hint().unwrap_or_default();
        report.skipped.push(format!(
            "{}: no dump supplied. Download one from {hint}",
            entry.id
        ));
        return;
    }
    // The block is what keeps a court-year of strangers out of the report, so an
    // identity with no usable surname must not silently match everyone.
    let block = xml::Block {
        surname_roots: id
            .names
            .iter()
            .filter_map(|n| n.surname.as_ref().map(|s| surname_root(s)))
            .collect(),
    };
    if block.surname_roots.is_empty() {
        report
            .skipped
            .push(format!("{}: identity has no surname to match on", entry.id));
        return;
    }

    for path in dumps {
        let evidence = record_dump(evidence_dir, Path::new(path), observed, report);
        match entry.dump_records_with(Path::new(path), observed, &block, opts.corroborates) {
            Ok(outcome) => {
                report.dump_seen += outcome.seen;
                report.dump_blocked += outcome.blocked;
                if outcome.truncated {
                    report
                        .truncated
                        .push(format!("{}: {}", entry.id, path.display()));
                }
                let corroborated = outcome.corroborated.clone();
                for r in outcome.records {
                    let is_corroborated = corroborated.contains(&r.id);
                    judge_with(entry, r, id, report, evidence.clone(), is_corroborated);
                }
            }
            Err(e) => report.errors.push((entry.id.clone(), e)),
        }
    }
}

/// Appends one row and hands back what it recorded, so the finding can carry it. An
/// absence is a claim too: a page that matched nothing is recorded all the same.
fn record(
    dir: Option<&Path>,
    source: &str,
    body: &[u8],
    observed: &str,
    report: &mut Report,
) -> Option<Evidence> {
    let dir = dir?;
    let preserved = crate::fetch::Cache::new(dir).path_for(source);
    let e = Evidence::of(
        source,
        body,
        observed,
        preserved.exists().then_some(preserved),
    );
    match evidence::append(dir, &e) {
        Ok(()) => {
            report.evidence_manifest = Some(evidence::manifest_path(dir));
            Some(e)
        }
        Err(err) => {
            report
                .errors
                .push(("evidence".into(), format!("{}: {err}", dir.display())));
            None
        }
    }
}

/// A dump is evidence as much as a page, and it is hashed by streaming so a court-year
/// never lands in memory just to be recorded.
fn record_dump(
    dir: Option<&Path>,
    path: &Path,
    observed: &str,
    report: &mut Report,
) -> Option<Evidence> {
    let dir = dir?;
    let (sha256, bytes) = match evidence::sha256_file(path) {
        Ok(v) => v,
        Err(err) => {
            report
                .errors
                .push(("evidence".into(), format!("{}: {err}", path.display())));
            return None;
        }
    };
    let e = Evidence {
        source: path.display().to_string(),
        sha256,
        bytes,
        observed: observed.to_string(),
        path: Some(path.to_path_buf()),
    };
    match evidence::append(dir, &e) {
        Ok(()) => {
            report.evidence_manifest = Some(evidence::manifest_path(dir));
            Some(e)
        }
        Err(err) => {
            report
                .errors
                .push(("evidence".into(), format!("{}: {err}", dir.display())));
            None
        }
    }
}

fn collect(
    entry: &SourceEntry,
    body: &str,
    url: &str,
    observed: &str,
    id: &Identity,
    report: &mut Report,
    evidence: Option<Evidence>,
) {
    let records = match entry.records_by_kind(body, url, observed) {
        Ok(records) => records,
        Err(e) => {
            report.errors.push((entry.id.clone(), e));
            return;
        }
    };
    for r in records {
        judge(entry, r, id, report, evidence.clone());
    }
}

fn judge(
    entry: &SourceEntry,
    record: Record,
    id: &Identity,
    report: &mut Report,
    evidence: Option<Evidence>,
) {
    judge_with(entry, record, id, report, evidence, false);
}

fn judge_with(
    entry: &SourceEntry,
    record: Record,
    id: &Identity,
    report: &mut Report,
    evidence: Option<Evidence>,
    corroborated: bool,
) {
    let linkage = fp_correlate::link_corroborated(id, &record, entry.kind, corroborated);
    match linkage.verdict {
        Verdict::Excluded => report.excluded += 1,
        Verdict::Unrelated => report.dismissed += 1,
        Verdict::Match | Verdict::Possible => report.findings.push(Finding {
            source: entry.source(),
            verified: entry.verified,
            record,
            linkage,
            protection: protection_for(entry.kind),
            evidence,
        }),
    }
}

fn rank(v: Verdict) -> u8 {
    match v {
        Verdict::Match => 0,
        Verdict::Possible => 1,
        Verdict::Unrelated => 2,
        Verdict::Excluded => 3,
    }
}

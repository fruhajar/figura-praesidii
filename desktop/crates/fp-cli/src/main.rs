//! `fp`: run a self-lookup, show the evidence, name the route.

mod report;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use fp_core::Identity;
use fp_correlate::Verdict;
use fp_lookup::{Catalog, Fetcher, OfflineFetcher, Query, ScanOptions, scan};
use fp_request::Disclosure;

const VERSION: &str = concat!("fp ", env!("CARGO_PKG_VERSION"));

const USAGE: &str = "\
fp, the Figura Praesidii self-lookup

  fp scan --identity me.json [options]   look yourself up and show what is exposed
  fp requests --identity me.json [opts]  draft the GDPR request for each finding
  fp sources [--catalog c.json]          list the sources and whether they are checked
  fp verify-sources [options]            check each source against the live site
  fp --version                           which build this is

Options
  --identity <file>   JSON description of yourself (required for scan)
  --catalog <file>    source catalog; the built-in one is used when omitted
  --locality <town>   scope the search; defaults to the town in your identity file
  --cache <dir>       store and reuse fetched pages here, and record what was read
                      in <dir>/evidence.jsonl: hash, size and date per body
  --dump <file>       a register open-data file to read (see `fp sources`)
  --dumps <dir>       read every .xml in this directory as a register dump
  --mirrors <dir>     load mirror registry entries from this directory (see mirrors/)
  --offline           serve only from the cache, send nothing
  --budget <n>        maximum requests per run (default 20)
  --out <file>        also write the report to a file. Off by default: the report is a
                      dossier on you, so saving it is your decision, not ours.
  --store <file>      keep this run in an encrypted store (age, passphrase)
  --passphrase-file <file>
                      first line is the store's passphrase. Not an argument and not an
                      environment variable, so it stays out of the process table
  --out-dir <dir>     requests only: write one letter per file into this directory
  --connections       use the surnames you recorded to corroborate a record. Off
                      unless asked, and never decisive on its own
  --include-possible  requests only: also draft letters for records that could still
                      be a namesake's. Read the evidence before sending any of them.

An identity file:
  {
    \"names\": [\"Jana Dvořáková\", \"Jana Marková\"],
    \"birth_date\": \"14.3.1981\",
    \"localities\": [\"Nuselská 123/45, Praha 4, 140 00\"],
    \"emails\": [\"jana@example.cz\"],
    \"name_rarity\": \"common\"
  }
";

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = argv.first().cloned() else {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    };
    let args = Args::parse(&argv[1..]);

    let result = match command.as_str() {
        "scan" => cmd_scan(&args),
        "requests" => cmd_requests(&args),
        "store" => cmd_store(&args),
        "track" => cmd_track(&args),
        "connections" => cmd_connections(&args),
        "forget" => cmd_forget(&args),
        "sources" => cmd_sources(&args),
        "verify-sources" => cmd_verify(&args),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        "version" | "--version" | "-V" => {
            println!("{VERSION}");
            return ExitCode::SUCCESS;
        }
        other => Err(format!("unknown command {other:?}. Try `fp help`.")),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("fp: {e}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    values: HashMap<String, String>,
    switches: HashSet<String>,
}

impl Args {
    fn parse(argv: &[String]) -> Self {
        let mut values = HashMap::new();
        let mut switches = HashSet::new();
        let mut i = 0;
        while i < argv.len() {
            let arg = argv[i].trim_start_matches("--").to_string();
            match argv.get(i + 1) {
                Some(next) if !next.starts_with("--") => {
                    values.insert(arg, next.clone());
                    i += 2;
                }
                _ => {
                    switches.insert(arg);
                    i += 1;
                }
            }
        }
        Self { values, switches }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    fn has(&self, key: &str) -> bool {
        self.switches.contains(key)
    }

    /// The catalog, with any mirror registry merged in. Mirrors arrive this way rather
    /// than per command so every command sees the same sources.
    fn catalog(&self) -> Result<Catalog, String> {
        let mut catalog = match self.get("catalog") {
            Some(path) => {
                Catalog::load(&PathBuf::from(path)).map_err(|e| format!("{path}: {e}"))?
            }
            None => Catalog::builtin(),
        };
        if let Some(dir) = self.get("mirrors") {
            fp_lookup::mirrors::merge_into(&mut catalog, Path::new(dir))?;
        }
        Ok(catalog)
    }
}

fn load_identity(args: &Args) -> Result<Identity, String> {
    let path = args.get("identity").ok_or("scan needs --identity <file>")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

/// Bulk dumps the user has downloaded. Read from disk, never fetched.
fn dumps(args: &Args) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    if let Some(file) = args.get("dump") {
        out.push(PathBuf::from(file));
    }
    if let Some(dir) = args.get("dumps") {
        let entries = std::fs::read_dir(dir).map_err(|e| format!("{dir}: {e}"))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("{dir}: {e}"))?.path();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
            {
                out.push(path);
            }
        }
        out.sort();
    }
    for path in &out {
        if !path.is_file() {
            return Err(format!("{}: not a file", path.display()));
        }
    }
    Ok(out)
}

fn fetcher(args: &Args) -> Result<Box<dyn Fetcher>, String> {
    let cache = args.get("cache").map(fp_lookup::Cache::new);
    let budget: u32 = args
        .get("budget")
        .unwrap_or("20")
        .parse()
        .map_err(|_| "--budget wants a number")?;

    if args.has("offline") {
        let dir = args
            .get("cache")
            .ok_or("--offline needs --cache <dir> to read from")?;
        return Ok(Box::new(OfflineFetcher::new(dir)));
    }
    #[cfg(feature = "http")]
    {
        Ok(Box::new(fp_lookup::HttpFetcher::new(budget, cache)))
    }
    #[cfg(not(feature = "http"))]
    {
        let _ = (cache, budget);
        Err("this build has no HTTP support; use --offline --cache <dir>".into())
    }
}

fn cmd_scan(args: &Args) -> Result<(), String> {
    let id = load_identity(args)?;
    let catalog = args.catalog()?;
    let mut fetcher = fetcher(args)?;
    let today = today();

    // Opt-in at both ends: a store alone is not enough, --connections is the ask.
    let connections = if args.has("connections") {
        Some(open_store(args)?)
    } else {
        None
    };
    let ask = connections
        .as_ref()
        .map(|s| move |root: &str| s.connections().contains_root(root));
    let opts = ScanOptions {
        locality: args.get("locality"),
        observed: &today,
        dumps: &dumps(args)?,
        evidence_dir: args.get("cache").map(Path::new),
        corroborates: ask.as_ref().map(|f| f as &dyn Fn(&str) -> bool),
    };
    let report = scan(&id, &catalog, fetcher.as_mut(), &opts);
    let text = report::render(&report, &id, args.get("locality"), &today);
    print!("{text}");

    if let Some(out) = args.get("out") {
        std::fs::write(out, &text).map_err(|e| format!("{out}: {e}"))?;
        eprintln!("fp: written to {out}. Keep it out of any synced folder.");
    }

    if args.get("store").is_some() {
        let mut store = open_store(args)?;
        store.append(stored_run(&report, args.get("locality"), &today));
        store.save().map_err(|e| e.to_string())?;
        eprintln!(
            "fp: this run kept in {}. Encrypted, and only as safe as your passphrase.",
            store.path().display()
        );
    }
    Ok(())
}

/// Maps a report into the stored shape. The store holds plain records on purpose, so its
/// format does not churn every time the correlator does, and it carries what the sources
/// published rather than what the user asserted about themselves.
fn stored_run(report: &fp_lookup::Report, locality: Option<&str>, today: &str) -> fp_store::Run {
    let findings = report
        .findings
        .iter()
        .map(|f| fp_store::Finding {
            source_id: f.source.id.clone(),
            source_title: f.source.title.clone(),
            source_kind: f.source.kind.label().to_string(),
            record_id: f.record.id.clone(),
            locator: f.record.locator.clone(),
            verdict: f.linkage.verdict.label().to_string(),
            bits: f.linkage.bits,
            remedy: f.protection.remedy.label().to_string(),
            evidence_sha256: f.evidence.as_ref().map(|e| e.sha256.clone()),
            published: f
                .record
                .attrs
                .iter()
                .map(|a| fp_store::Published {
                    kind: a.kind().to_string(),
                    value: a.raw().to_string(),
                })
                .collect(),
        })
        .collect();

    fp_store::Run {
        // The date plus a counter is enough to name a run uniquely in one store, and it
        // reads better in `fp forget --run` than a random identifier.
        id: format!("{today}-{}", report.findings.len() + report.excluded + 1),
        observed: today.to_string(),
        locality: locality.map(str::to_string),
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        findings,
        ruled_out: report.excluded,
        dismissed: report.dismissed,
    }
}

/// Drafts a letter per finding. Deliberately a separate command rather than part of
/// `scan`: a request asserts to a controller that the record is yours, so it should
/// take a second deliberate step after the evidence has been read.
fn cmd_requests(args: &Args) -> Result<(), String> {
    let id = load_identity(args)?;
    let catalog = args.catalog()?;
    let mut fetcher = fetcher(args)?;
    let today = today();

    // Opt-in at both ends: a store alone is not enough, --connections is the ask.
    let connections = if args.has("connections") {
        Some(open_store(args)?)
    } else {
        None
    };
    let ask = connections
        .as_ref()
        .map(|s| move |root: &str| s.connections().contains_root(root));
    let opts = ScanOptions {
        locality: args.get("locality"),
        observed: &today,
        dumps: &dumps(args)?,
        evidence_dir: args.get("cache").map(Path::new),
        corroborates: ask.as_ref().map(|f| f as &dyn Fn(&str) -> bool),
    };
    let report = scan(&id, &catalog, fetcher.as_mut(), &opts);
    let include_possible = args.has("include-possible");

    let mut requests = Vec::new();
    let mut held_back = 0;
    for f in &report.findings {
        if f.linkage.verdict != Verdict::Match && !include_possible {
            held_back += 1;
            continue;
        }
        requests.push(fp_request::build(&Disclosure {
            source: &f.source,
            record: &f.record,
            linkage: &f.linkage,
            protection: &f.protection,
            verified: f.verified,
            copies_from_title: f
                .source
                .copies_from
                .as_deref()
                .and_then(|id| catalog.get(id))
                .map(|e| e.title.clone()),
        }));
    }

    print!("{}", report::render_requests(&requests, held_back, &report));

    if args.get("store").is_some() {
        let mut store = open_store(args)?;
        let mut added = 0;
        for r in &requests {
            if store.track(fp_store::TrackedRequest {
                id: r.filename().trim_end_matches(".txt").to_string(),
                source_id: r.source_id.clone(),
                kind: r.kind.slug().to_string(),
                recipient: r.recipient.as_ref().map(|c| c.name.clone()),
                locator: r.locator.clone(),
                drafted: today.clone(),
                sent: None,
                due: None,
                extended_due: None,
                answered: None,
                outcome: None,
            }) {
                added += 1;
            }
        }
        store.save().map_err(|e| e.to_string())?;
        eprintln!(
            "fp: {added} new request(s) tracked in {}. Run `fp track` once you have sent one.",
            store.path().display()
        );
    }

    if let Some(dir) = args.get("out-dir") {
        std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
        for r in &requests {
            let path = PathBuf::from(dir).join(r.filename());
            std::fs::write(&path, &r.body).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        eprintln!(
            "fp: {} letter(s) written to {dir}. Read the warnings above before sending any.",
            requests.len()
        );
    }
    Ok(())
}

/// Opens the store named by --store, or says what is missing. Both flags are required
/// together: a store with no passphrase and a passphrase with no store are both
/// mistakes worth naming.
fn open_store(args: &Args) -> Result<fp_store::Store, String> {
    let path = args.get("store").ok_or("this needs --store <file>")?;
    let pass_file = args
        .get("passphrase-file")
        .ok_or("this needs --passphrase-file <file>")?;
    let passphrase =
        fp_store::passphrase_from_file(Path::new(pass_file)).map_err(|e| e.to_string())?;
    fp_store::Store::open(Path::new(path), &passphrase).map_err(|e| e.to_string())
}

/// What previous runs found. The store is the only place this tool keeps anything, and
/// it prints a summary rather than the whole dossier: the report is for reading, the
/// store is for comparing.
fn cmd_store(args: &Args) -> Result<(), String> {
    let store = open_store(args)?;
    if store.runs().is_empty() {
        println!("{}: no runs kept", store.path().display());
        return Ok(());
    }
    for run in store.runs() {
        println!(
            "run {} on {} ({}), fp {}: {} finding(s), {} ruled out, {} dismissed",
            run.id,
            run.observed,
            run.locality.as_deref().unwrap_or("whole country"),
            if run.tool_version.is_empty() {
                "?"
            } else {
                &run.tool_version
            },
            run.findings.len(),
            run.ruled_out,
            run.dismissed
        );
        for f in &run.findings {
            println!(
                "  {:<24} {:<14} {:>5.0} bits  {}{}",
                f.source_id,
                f.verdict,
                f.bits,
                f.remedy,
                f.evidence_sha256
                    .as_deref()
                    .map(|h| format!("  sha256 {}", &h[..12.min(h.len())]))
                    .unwrap_or_default()
            );
        }
    }
    Ok(())
}

/// Forgetting is explicit, never a sweep on open: deleting someone's own evidence
/// silently would be invisible exactly when it mattered.
/// Surnames the user records to corroborate their own records. Permitted by the scope
/// amendment of 2026-12-04 under five conditions; this command carries two of them: the
/// name is hashed on the way in and cannot be printed back.
fn cmd_connections(args: &Args) -> Result<(), String> {
    let mut store = open_store(args)?;

    if let Some(name) = args.get("add") {
        let root = fp_core::name::surname_root(&fp_core::text::fold(name));
        if root.is_empty() {
            return Err("that is not a surname".into());
        }
        let added = store.connections_mut().add_root(&root);
        store.save().map_err(|e| e.to_string())?;
        println!(
            "{}: {} recorded. {} connection(s) in total.",
            store.path().display(),
            if added { "surname" } else { "already" },
            store.connections().len()
        );
        println!(
            "  Stored as a salted hash. It will corroborate a record of yours that holds\n               another person with that surname, and it will never be printed, sent or used\n               to look anyone up."
        );
        return Ok(());
    }

    if args.has("forget-all") {
        let dropped = store.connections_mut().forget_all();
        store.save().map_err(|e| e.to_string())?;
        println!(
            "{}: {dropped} connection(s) forgotten",
            store.path().display()
        );
        return Ok(());
    }

    let n = store.connections().len();
    if n == 0 {
        println!("{}: none recorded", store.path().display());
    } else {
        println!(
            "{}: {n} connection(s) recorded, as salted hashes.",
            store.path().display()
        );
        println!("  They cannot be listed back: that is the point of storing them this way.");
    }
    Ok(())
}

/// The statutory clock. The tool never sends anything, so sending is a step the user
/// records, and the status is computed from the dates rather than stored.
fn cmd_track(args: &Args) -> Result<(), String> {
    let mut store = open_store(args)?;
    let on = args
        .get("on")
        .map(str::to_string)
        .unwrap_or_else(fp_store::date::today);
    let today = fp_store::date::today();

    if let Some(id) = args.get("sent") {
        let request = store
            .request_mut(id)
            .ok_or_else(|| format!("no tracked request {id:?}; run `fp track` for the list"))?;
        request.mark_sent(&on)?;
        let due = request.due.clone().unwrap_or_default();
        store.save().map_err(|e| e.to_string())?;
        println!("{id}: sent {on}, reply due {due}");
        return Ok(());
    }
    if let Some(id) = args.get("answered") {
        let outcome = args.get("outcome").map(str::to_string);
        let request = store
            .request_mut(id)
            .ok_or_else(|| format!("no tracked request {id:?}; run `fp track` for the list"))?;
        request.answered = Some(on.clone());
        request.outcome = outcome;
        store.save().map_err(|e| e.to_string())?;
        println!("{id}: answered {on}");
        return Ok(());
    }

    if let Some(path) = args.get("ics") {
        let ics = report::ics(store.requests(), &today);
        std::fs::write(path, &ics).map_err(|e| format!("{path}: {e}"))?;
        let open = store
            .requests()
            .iter()
            .filter(|r| r.due.is_some() && r.answered.is_none())
            .count();
        eprintln!(
            "fp: {open} deadline(s) written to {path}. It names the controller and a request \
             id, never you."
        );
        return Ok(());
    }

    print!("{}", report::render_tracked(store.requests(), &today));
    Ok(())
}

fn cmd_forget(args: &Args) -> Result<(), String> {
    let mut store = open_store(args)?;
    let dropped = if args.has("all") {
        store.forget_all()
    } else if let Some(id) = args.get("run") {
        store.forget_run(id)
    } else if let Some(date) = args.get("before") {
        store.forget_before(date)
    } else {
        return Err("say what to forget: --all, --run <id> or --before <YYYY-MM-DD>".into());
    };
    store.save().map_err(|e| e.to_string())?;
    println!("{}: {dropped} run(s) forgotten", store.path().display());
    Ok(())
}

fn cmd_sources(args: &Args) -> Result<(), String> {
    let catalog = args.catalog()?;
    println!(
        "{:<20} {:<18} {:<9} {:<8} title",
        "id", "kind", "checked", "enabled"
    );
    for s in &catalog.sources {
        println!(
            "{:<20} {:<18} {:<9} {:<8} {}",
            s.id,
            s.kind.label(),
            if s.verified { "yes" } else { "NO" },
            if s.enabled { "yes" } else { "no" },
            s.title
        );
        if let Some(hint) = s.dump_hint() {
            println!("  bulk open data, download from {hint}");
        }
        if let Some(notes) = &s.notes {
            println!("  {notes}");
        }
    }
    Ok(())
}

/// Reachability and label presence, which is all an automated check can honestly claim.
/// Whether the right field was picked up is still a human's call.
fn cmd_verify(args: &Args) -> Result<(), String> {
    let catalog = args.catalog()?;
    let id = load_identity(args)?;
    let queries = Query::from_identity(&id, args.get("locality"));
    let query = queries.first().ok_or("identity has no usable name")?;
    let dumps = dumps(args)?;
    let mut fetcher = fetcher(args)?;
    let today = today();

    for entry in catalog.sources.iter().filter(|e| e.enabled) {
        // A dump source answers from disk, so there is no URL to probe.
        if entry.dump.is_some() {
            verify_dump(entry, &dumps, &today, &id);
            continue;
        }
        let Some(url) = entry.url_for(query) else {
            println!(
                "{:<24} not asked: needs a locality or an IČO this identity does not give",
                entry.id
            );
            continue;
        };
        match fetcher.get(&url, entry.min_interval_ms()) {
            Ok(body) => match entry.records_by_kind(&body, &url, &today) {
                Ok(records) => {
                    println!(
                        "{:<24} reachable, {} record(s), fields read: {}",
                        entry.id,
                        records.len(),
                        fields_read(&records)
                    );
                    if records.is_empty() {
                        println!(
                            "  nothing parsed. Either the name is absent, or the {} are wrong.",
                            match entry.extract.kind {
                                fp_lookup::catalog::ExtractKind::Json => "paths",
                                _ => "labels",
                            }
                        );
                    }
                }
                Err(e) => println!("{:<24} reachable, but {e}", entry.id),
            },
            Err(e) => println!("{:<24} {e}", entry.id),
        }
    }
    println!("\nMark a source verified in the catalog only after reading a page by hand.");
    Ok(())
}

fn verify_dump(entry: &fp_lookup::SourceEntry, dumps: &[PathBuf], today: &str, id: &Identity) {
    if dumps.is_empty() {
        println!(
            "{:<24} bulk dump, nothing to check. Download one from {} and pass --dump",
            entry.id,
            entry.dump_hint().unwrap_or_default()
        );
        return;
    }
    let block = fp_lookup::xml::Block {
        surname_roots: id
            .names
            .iter()
            .filter_map(|n| n.surname.as_ref().map(|s| fp_core::name::surname_root(s)))
            .collect(),
    };
    for path in dumps {
        match entry.dump_records(path, today, &block) {
            Ok(outcome) => {
                println!(
                    "{:<24} {} read, {} kept, {} other surnames; fields read: {}",
                    entry.id,
                    outcome.seen,
                    outcome.records.len(),
                    outcome.blocked,
                    fields_read(&outcome.records)
                );
                if outcome.seen == 0 {
                    println!("  no person elements found: extract.record_element is wrong.");
                }
            }
            Err(e) => println!("{:<24} {}: {e}", entry.id, path.display()),
        }
    }
}

/// Which configured fields actually produced a value, which is the only thing an
/// automated check can honestly say about a guessed source shape.
fn fields_read(records: &[fp_core::Record]) -> String {
    let mut kinds: Vec<&str> = records
        .iter()
        .flat_map(|r| r.attrs.iter().map(|a| a.kind()))
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    if kinds.is_empty() {
        "none".to_string()
    } else {
        kinds.join(", ")
    }
}

/// Days since the epoch to a civil date, so the crate needs no clock dependency.
fn today() -> String {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant's algorithm, shifted to a March-based year.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The version is read from the manifest, never written twice: a report is evidence,
    /// and evidence that misstates what produced it is worse than evidence with no
    /// version at all.
    #[test]
    fn the_version_comes_from_the_manifest() {
        assert_eq!(VERSION, format!("fp {}", env!("CARGO_PKG_VERSION")));
        assert!(VERSION.starts_with("fp 0."), "{VERSION}");
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_775), (2026, 11, 18));
    }

    #[test]
    fn args_split_values_from_switches() {
        let argv: Vec<String> = ["--identity", "me.json", "--offline", "--budget", "5"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let args = Args::parse(&argv);
        assert_eq!(args.get("identity"), Some("me.json"));
        assert_eq!(args.get("budget"), Some("5"));
        assert!(args.has("offline"));
    }
}

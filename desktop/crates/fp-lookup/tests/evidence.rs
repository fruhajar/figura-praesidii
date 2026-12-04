use std::fs;
use std::path::{Path, PathBuf};

use fp_core::Identity;
use fp_lookup::{Cache, Catalog, OfflineFetcher, ScanOptions, evidence, scan};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dump-sample.xml")
}

fn me() -> Identity {
    serde_json::from_str(
        r#"{"names":["Jana Dvořáková"],
            "birth_date":"14.3.1981",
            "localities":["Nuselská 123/45, Praha 4, 140 00"]}"#,
    )
    .unwrap()
}

const PAGE: &str = r#"<html><body>
<p>Jméno: Jana Dvořáková</p><p>Narozena: 3/1981</p><p>Adresa: Nuselská, Praha 4</p>
</body></html>"#;

fn catalog() -> Catalog {
    serde_json::from_str(
        r#"{"sources":[{
            "id":"vypis.test",
            "title":"Výpis",
            "kind":"commercial_mirror",
            "verified":true,
            "query":{"url":"https://vypis.test/osoba?jmeno={name}"},
            "extract":{"record_split":"Jméno","fields":[
                {"kind":"name","labels":["Jméno"]},
                {"kind":"birth_date","labels":["Narozena"]},
                {"kind":"address","labels":["Adresa"]}]}
        }]}"#,
    )
    .unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fp-ev-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn rows(d: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(evidence::manifest_path(d))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn a_scan_records_the_bytes_each_finding_rests_on() {
    let d = dir("page");
    let cache = Cache::new(&d);
    let url = "https://vypis.test/osoba?jmeno=Jana%20Dvo%C5%99%C3%A1kov%C3%A1";
    cache.write(url, PAGE).unwrap();

    let mut fetcher = OfflineFetcher::new(&d);
    let opts = ScanOptions {
        locality: None,
        observed: "2026-12-04",
        dumps: &[],
        evidence_dir: Some(&d),
        corroborates: None,
    };
    let report = scan(&me(), &catalog(), &mut fetcher, &opts);

    let rows = rows(&d);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["source"], url);
    assert_eq!(rows[0]["sha256"], evidence::sha256_hex(PAGE.as_bytes()));
    assert_eq!(rows[0]["bytes"], PAGE.len());
    assert_eq!(rows[0]["observed"], "2026-12-04");
    // The preserved copy is the cache entry the user already asked for.
    assert_eq!(rows[0]["path"], cache.path_for(url).display().to_string());

    let f = &report.findings[0];
    let e = f.evidence.as_ref().unwrap();
    assert_eq!(e.sha256, evidence::sha256_hex(PAGE.as_bytes()));
    assert_eq!(e.short_hash().len(), 12);
    assert_eq!(report.evidence_manifest, Some(evidence::manifest_path(&d)));
}

/// A dump is evidence as much as a page, and a finding has to be traceable to the exact
/// file that produced it.
#[test]
fn a_dump_is_recorded_with_its_own_hash() {
    let d = dir("dump");
    let mut fetcher = OfflineFetcher::new(&d);
    let dumps = vec![fixture()];
    let opts = ScanOptions {
        locality: Some("praha"),
        observed: "2026-12-04",
        dumps: &dumps,
        evidence_dir: Some(&d),
        corroborates: None,
    };
    let report = scan(&me(), &Catalog::builtin(), &mut fetcher, &opts);

    let dump_rows: Vec<_> = rows(&d)
        .into_iter()
        .filter(|r| r["source"].as_str().unwrap().ends_with(".xml"))
        .collect();
    assert_eq!(dump_rows.len(), 1, "{dump_rows:?}");
    let (hash, bytes) = evidence::sha256_file(&fixture()).unwrap();
    assert_eq!(dump_rows[0]["sha256"], hash);
    assert_eq!(dump_rows[0]["bytes"], bytes);

    let from_dump = report
        .findings
        .iter()
        .find(|f| f.source.id == "dataor.justice.cz")
        .expect("a finding from the dump");
    assert_eq!(from_dump.evidence.as_ref().unwrap().sha256, hash);
}

/// c3: without a cache directory nothing new is written, because that is the only place
/// the user asked for writing.
#[test]
fn no_cache_directory_means_no_manifest() {
    let d = dir("nowrite");
    let cache = Cache::new(&d);
    cache
        .write(
            "https://vypis.test/osoba?jmeno=Jana%20Dvo%C5%99%C3%A1kov%C3%A1",
            PAGE,
        )
        .unwrap();

    let mut fetcher = OfflineFetcher::new(&d);
    let opts = ScanOptions {
        locality: None,
        observed: "2026-12-04",
        dumps: &[],
        evidence_dir: None,
        corroborates: None,
    };
    let report = scan(&me(), &catalog(), &mut fetcher, &opts);

    assert!(!report.findings.is_empty());
    assert!(report.findings[0].evidence.is_none());
    assert_eq!(report.evidence_manifest, None);
    assert!(!evidence::manifest_path(&d).exists());
}

/// A body that matched nothing is recorded all the same: an absence is a claim too.
#[test]
fn a_page_that_matches_nobody_is_still_recorded() {
    let d = dir("nomatch");
    Cache::new(&d)
        .write(
            "https://vypis.test/osoba?jmeno=Jana%20Dvo%C5%99%C3%A1kov%C3%A1",
            "<html><body><p>Nenalezeno</p></body></html>",
        )
        .unwrap();

    let mut fetcher = OfflineFetcher::new(&d);
    let opts = ScanOptions {
        locality: None,
        observed: "2026-12-04",
        dumps: &[],
        evidence_dir: Some(&d),
        corroborates: None,
    };
    let report = scan(&me(), &catalog(), &mut fetcher, &opts);

    assert!(report.findings.is_empty());
    assert_eq!(rows(&d).len(), 1);
}

#[test]
fn two_runs_append_rather_than_overwrite() {
    let d = dir("append");
    Cache::new(&d)
        .write(
            "https://vypis.test/osoba?jmeno=Jana%20Dvo%C5%99%C3%A1kov%C3%A1",
            PAGE,
        )
        .unwrap();

    for expected in 1..=2 {
        let mut fetcher = OfflineFetcher::new(&d);
        let opts = ScanOptions {
            locality: None,
            observed: "2026-12-04",
            dumps: &[],
            evidence_dir: Some(&d),
            corroborates: None,
        };
        scan(&me(), &catalog(), &mut fetcher, &opts);
        assert_eq!(rows(&d).len(), expected);
    }
}

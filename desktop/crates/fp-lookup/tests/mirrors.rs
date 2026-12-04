use std::fs;
use std::path::PathBuf;

use fp_core::SourceKind;
use fp_lookup::mirrors::{MirrorEntry, load_dir, merge_into};
use fp_lookup::{Catalog, Query};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fp-mirrors-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

const ENTRY: &str = r#"{
  "host": "vypis.example",
  "title": "Výpis osob",
  "copies_from": "or.justice.cz",
  "opt_out_url": "https://vypis.example/gdpr",
  "controller": {"name": "Výpis s.r.o.", "email": "info@vypis.example"},
  "notes": "Found by searching my own name.",
  "query": {"url": "https://vypis.example/osoba?jmeno={name}&mesto={locality}"},
  "extract": {
    "record_split": "Jméno",
    "fields": [
      {"kind": "name", "labels": ["Jméno"]},
      {"kind": "birth_date", "labels": ["Narozena"]},
      {"kind": "address", "labels": ["Adresa"]}
    ]
  }
}"#;

#[test]
fn an_entry_becomes_a_commercial_mirror_source() {
    let d = dir("one");
    fs::write(d.join("vypis.example.json"), ENTRY).unwrap();

    let sources = load_dir(&d).unwrap();
    assert_eq!(sources.len(), 1);
    let s = &sources[0];
    assert_eq!(s.id, "vypis.example");
    assert_eq!(s.kind, SourceKind::CommercialMirror);
    assert_eq!(s.copies_from.as_deref(), Some("or.justice.cz"));
    assert_eq!(s.controller.as_ref().unwrap().name, "Výpis s.r.o.");
    // Unverified unless the file says otherwise, like every other source.
    assert!(!s.verified);
    // The opt-out route reaches the report without the engine needing a field for it.
    assert!(
        s.notes
            .as_deref()
            .unwrap()
            .contains("https://vypis.example/gdpr"),
        "{:?}",
        s.notes
    );

    let q = Query {
        full_name: "Jana Dvořáková".into(),
        surname: Some("dvorakova".into()),
        given: Some("jana".into()),
        locality: Some("praha".into()),
        birth_year: Some(1981),
        icos: vec![],
    };
    assert_eq!(
        s.url_for(&q).as_deref(),
        Some("https://vypis.example/osoba?jmeno=Jana%20Dvo%C5%99%C3%A1kov%C3%A1&mesto=praha")
    );
}

/// A file must not be able to claim a route it is not entitled to: the register's own
/// entry is immovable, a mirror's is not.
#[test]
fn the_kind_is_forced_whatever_the_file_claims() {
    let d = dir("kind");
    let claiming = ENTRY.replace(
        r#""title": "Výpis osob","#,
        r#""title": "Výpis osob", "kind": "public_register","#,
    );
    fs::write(d.join("a.json"), claiming).unwrap();
    assert_eq!(load_dir(&d).unwrap()[0].kind, SourceKind::CommercialMirror);
}

#[test]
fn a_human_who_read_the_page_may_mark_it_verified() {
    let d = dir("verified");
    fs::write(
        d.join("a.json"),
        ENTRY.replace(r#""notes":"#, r#""verified": true, "notes":"#),
    )
    .unwrap();
    assert!(load_dir(&d).unwrap()[0].verified);
}

#[test]
fn only_json_is_read_and_an_empty_registry_is_not_an_error() {
    let d = dir("mixed");
    fs::write(d.join("a.json"), ENTRY).unwrap();
    fs::write(d.join("README.md"), "not an entry").unwrap();
    fs::write(d.join("notes.txt"), "nor this").unwrap();
    assert_eq!(load_dir(&d).unwrap().len(), 1);

    let empty = dir("empty");
    assert!(load_dir(&empty).unwrap().is_empty());
}

#[test]
fn a_registry_entry_cannot_shadow_a_catalog_source() {
    let d = dir("clash");
    fs::write(
        d.join("a.json"),
        ENTRY.replace("vypis.example", "dataor.justice.cz"),
    )
    .unwrap();

    let mut catalog = Catalog::builtin();
    let err = merge_into(&mut catalog, &d).unwrap_err();
    assert!(err.contains("dataor.justice.cz"), "{err}");
    assert!(err.contains("already exists"), "{err}");
}

#[test]
fn merging_adds_every_entry_to_the_catalog() {
    let d = dir("merge");
    fs::write(d.join("a.json"), ENTRY).unwrap();
    fs::write(
        d.join("b.json"),
        ENTRY.replace("vypis.example", "jiny.example"),
    )
    .unwrap();

    let mut catalog = Catalog::builtin();
    let before = catalog.sources.len();
    assert_eq!(merge_into(&mut catalog, &d).unwrap(), 2);
    assert_eq!(catalog.sources.len(), before + 2);
    assert_eq!(
        catalog.get("jiny.example").unwrap().kind,
        SourceKind::CommercialMirror
    );
}

/// The shipped registry is a template and nothing else.
#[test]
fn the_shipped_registry_names_no_real_host() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../mirrors");
    let sources = load_dir(&root).unwrap();
    assert!(
        !sources.is_empty(),
        "the registry should at least hold a template"
    );
    for s in &sources {
        assert!(
            s.id.ends_with(".example") || s.id.ends_with(".test") || s.id.ends_with(".invalid"),
            "shipped registry names a real host: {}",
            s.id
        );
        assert!(
            !s.verified,
            "a shipped template cannot be verified: {}",
            s.id
        );
    }
}

#[test]
fn a_malformed_entry_names_its_file() {
    let d = dir("broken");
    fs::write(d.join("bad.json"), "{ not json").unwrap();
    let err = load_dir(&d).unwrap_err();
    assert!(err.contains("bad.json"), "{err}");

    let missing = MirrorEntry::load(&d.join("nope.json")).unwrap_err();
    assert!(missing.contains("nope.json"), "{missing}");
}

use std::fs;
use std::path::PathBuf;

use fp_store::{Finding, Published, Run, Store, passphrase_from_file};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fp-store-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(id: &str, observed: &str) -> Run {
    Run {
        id: id.into(),
        observed: observed.into(),
        locality: Some("praha".into()),
        tool_version: "0.3.0".into(),
        findings: vec![Finding {
            source_id: "ares.test".into(),
            source_title: "ARES".into(),
            source_kind: "public register".into(),
            record_id: "ares.test-1".into(),
            locator: Some("https://ares.test/x?ico=12345679".into()),
            verdict: "yours".into(),
            bits: 42.0,
            remedy: "immovable".into(),
            evidence_sha256: Some("a".repeat(64)),
            published: vec![Published {
                kind: "name".into(),
                value: "Jana Dvořáková".into(),
            }],
        }],
        ruled_out: 3,
        dismissed: 0,
    }
}

#[test]
fn a_store_round_trips_and_keeps_nothing_in_plaintext() {
    let d = dir("roundtrip");
    let path = d.join("findings.age");

    let mut store = Store::open(&path, "correct horse").unwrap();
    assert!(store.runs().is_empty());
    store.append(run("r1", "2026-12-04"));
    store.save().unwrap();

    let raw = fs::read(&path).unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(text.starts_with("age-encryption.org/v1"), "not an age file");
    for secret in ["Dvo", "Nuselsk", "ares.test", "12345679"] {
        assert!(!text.contains(secret), "plaintext leaked: {secret}");
    }

    let reopened = Store::open(&path, "correct horse").unwrap();
    assert_eq!(reopened.runs().len(), 1);
    assert_eq!(
        reopened.runs()[0].findings[0].published[0].value,
        "Jana Dvořáková"
    );
    assert_eq!(reopened.runs()[0].ruled_out, 3);
}

/// A wrong passphrase must never read as an empty store: a user who then scanned again
/// would overwrite their own evidence.
#[test]
fn a_wrong_passphrase_is_an_error_not_an_empty_store() {
    let d = dir("wrongpass");
    let path = d.join("findings.age");
    let mut store = Store::open(&path, "right").unwrap();
    store.append(run("r1", "2026-12-04"));
    store.save().unwrap();

    let err = Store::open(&path, "wrong").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("passphrase"), "{text}");
    assert!(text.contains("findings.age"), "{text}");
}

#[test]
fn runs_append_and_can_be_forgotten_one_at_a_time() {
    let d = dir("forget");
    let path = d.join("findings.age");
    let mut store = Store::open(&path, "p").unwrap();
    store.append(run("r1", "2026-11-01"));
    store.append(run("r2", "2026-12-01"));
    store.append(run("r3", "2026-12-04"));
    store.save().unwrap();

    let mut store = Store::open(&path, "p").unwrap();
    assert_eq!(store.runs().len(), 3);
    assert_eq!(store.forget_run("r2"), 1);
    assert_eq!(store.forget_run("r2"), 0);
    // Retention is explicit, and compares ISO dates as strings on purpose.
    assert_eq!(store.forget_before("2026-12-02"), 1);
    assert_eq!(store.runs().len(), 1);
    assert_eq!(store.runs()[0].id, "r3");
    store.save().unwrap();

    let mut store = Store::open(&path, "p").unwrap();
    assert_eq!(store.forget_all(), 1);
    store.save().unwrap();
    assert!(Store::open(&path, "p").unwrap().runs().is_empty());
}

#[test]
fn a_store_written_by_another_format_is_refused_with_its_number() {
    let d = dir("format");
    let path = d.join("findings.age");
    let plain = br#"{"format":99,"runs":[]}"#;
    let sealed = age::encrypt(
        &age::scrypt::Recipient::new(age::secrecy::SecretString::from("p".to_string())),
        plain,
    )
    .unwrap();
    fs::write(&path, sealed).unwrap();

    let err = Store::open(&path, "p").unwrap_err().to_string();
    assert!(err.contains("99"), "{err}");
}

#[test]
fn a_store_never_prints_its_passphrase() {
    let d = dir("debug");
    let store = Store::open(&d.join("findings.age"), "correct horse").unwrap();
    let shown = format!("{store:?}");
    assert!(!shown.contains("correct horse"), "{shown}");
    assert!(shown.contains("findings.age"), "{shown}");
}

#[test]
fn the_passphrase_comes_from_the_first_line_of_a_file() {
    let d = dir("pass");
    let path = d.join("pass");
    fs::write(&path, "  secret phrase  \nignored second line\n").unwrap();
    assert_eq!(passphrase_from_file(&path).unwrap(), "secret phrase");

    fs::write(&path, "\n").unwrap();
    assert!(
        passphrase_from_file(&path)
            .unwrap_err()
            .to_string()
            .contains("empty")
    );
}

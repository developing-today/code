//! Integration regression tests for `id_core::diagnostic_envelope` (Refs #22119).

use std::collections::BTreeMap;

use anyhow::Result;
use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn base_record() -> BTreeMap<String, String> {
    let mut rec = BTreeMap::new();
    rec.insert(String::from("operation_category"), String::from("sync"));
    rec.insert(String::from("capability_class"), String::from("store"));
    rec.insert(String::from("app_version"), String::from("1.4.2"));
    rec.insert(String::from("outcome"), String::from("ok"));
    rec.insert(String::from("evidence_source"), String::from("local"));
    rec
}

#[test]
fn vocabulary_roundtrip_and_hour_bucket_alignment() {
    assert_eq!(ALLOWLIST.len(), 5);
    assert_eq!(BUCKET_SECS, 3_600);
    assert_eq!(SMALL_CELL_FLOOR, 5);

    for cat in [
        Category::Sync,
        Category::Share,
        Category::Auth,
        Category::Storage,
        Category::Render,
        Category::Network,
        Category::Update,
        Category::Other,
    ] {
        assert_eq!(Category::parse(cat.as_str()), Some(cat));
    }
    assert_eq!(Category::parse("unknown-category"), None);

    for outcome in [
        Outcome::Ok,
        Outcome::Refused,
        Outcome::Error,
        Outcome::Timeout,
        Outcome::Cancelled,
    ] {
        assert_eq!(Outcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(Outcome::parse("panic"), None);

    for src in [
        EvidenceSource::Local,
        EvidenceSource::Peer,
        EvidenceSource::Server,
        EvidenceSource::SelfTest,
    ] {
        assert_eq!(EvidenceSource::parse(src.as_str()), Some(src));
    }
    assert_eq!(EvidenceSource::parse("remote"), None);

    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(3_599), 0);
    assert_eq!(bucket(3_600), 3_600);
    assert_eq!(bucket(7_199), 3_600);
    assert_eq!(bucket(7_200), 7_200);
}

#[test]
fn from_record_drops_non_allowlisted_fields_and_keeps_counts_separate() -> Result<()> {
    let mut rec = base_record();
    rec.insert(String::from("resource_name"), String::from("secret-doc"));
    rec.insert(String::from("bearer_grant"), String::from("should-drop"));

    let counts = DiagnosticCounts {
        attempts: 3,
        admitted: 2,
        fuel: 500,
        bytes_sent: 1024,
        bytes_decoded: 2048,
    };

    let built = DiagnosticEnvelope::from_record(&rec, counts)?;
    assert_eq!(built.envelope.category, Category::Sync);
    assert_eq!(built.envelope.capability_class, "store");
    assert_eq!(built.envelope.app_version, (1, 4, 2));
    assert_eq!(built.envelope.outcome, Outcome::Ok);
    assert_eq!(built.envelope.evidence, EvidenceSource::Local);
    assert_eq!(built.envelope.counts, counts);

    assert_eq!(
        built.dropped,
        vec![String::from("bearer_grant"), String::from("resource_name")]
    );

    let exported = built.envelope.to_json();
    assert_eq!(exported["operation_category"], "sync");
    assert_eq!(exported["capability_class"], "store");
    assert_eq!(exported["app_version"], "1.4.2");
    assert_eq!(exported["outcome"], "ok");
    assert_eq!(exported["evidence_source"], "local");
    assert!(exported.get("resource_name").is_none());
    assert!(exported.get("bearer_grant").is_none());
    Ok(())
}

#[test]
fn from_record_rejects_missing_invalid_and_token_like_values() {
    let mut missing = base_record();
    missing.remove("outcome");
    assert_eq!(
        DiagnosticEnvelope::from_record(&missing, DiagnosticCounts::default()),
        Err(EnvelopeError::Missing("outcome"))
    );

    let mut invalid_ver = base_record();
    invalid_ver.insert(String::from("app_version"), String::from("not-semver"));
    assert_eq!(
        DiagnosticEnvelope::from_record(&invalid_ver, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("app_version"))
    );

    let mut token_rec = base_record();
    token_rec.insert(
        String::from("capability_class"),
        String::from("Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig"),
    );
    // Current contract (src/diagnostic_envelope.rs `token_like` /
    // `capability_class`): TokenLike is only a contiguous >=24-char
    // alphanumeric/`_`/`-` value; a spaced, dotted Bearer JWT is not
    // token-like under that definition and is refused as an invalid
    // capability class instead. The record is still refused fail-closed.
    assert_eq!(
        DiagnosticEnvelope::from_record(&token_rec, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("capability_class"))
    );
}

#[test]
fn aggregate_suppresses_cells_below_small_cell_floor() -> Result<()> {
    let ok_env =
        DiagnosticEnvelope::from_record(&base_record(), DiagnosticCounts::default())?.envelope;
    let mut timeout_rec = base_record();
    timeout_rec.insert(String::from("outcome"), String::from("timeout"));
    let timeout_env =
        DiagnosticEnvelope::from_record(&timeout_rec, DiagnosticCounts::default())?.envelope;

    let mut batch = Vec::new();
    for _ in 0..SMALL_CELL_FLOOR {
        batch.push(ok_env.clone());
    }
    for _ in 0..(SMALL_CELL_FLOOR - 1) {
        batch.push(timeout_env.clone());
    }

    let summary = aggregate(&batch, SMALL_CELL_FLOOR);
    assert_eq!(
        summary.get(&(Category::Sync, Outcome::Ok)),
        Some(&SMALL_CELL_FLOOR)
    );
    assert!(!summary.contains_key(&(Category::Sync, Outcome::Timeout)));
    Ok(())
}

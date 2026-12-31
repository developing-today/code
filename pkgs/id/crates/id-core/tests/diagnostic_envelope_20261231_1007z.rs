//! Integration tests for `id_core::diagnostic_envelope` allowlist filtering,
//! token-like rejection, hour bucketing, JSON export, and small-cell aggregation.
//!
//! Refs #22119.

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn base_record() -> BTreeMap<String, String> {
    [
        ("operation_category", "sync"),
        ("capability_class", "store.v1"),
        ("app_version", "2.4.10"),
        ("outcome", "ok"),
        ("evidence_source", "local"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

#[test]
fn vocabulary_round_trips_and_rejects_unknown_words() {
    assert_eq!(ALLOWLIST.len(), 5);
    assert_eq!(BUCKET_SECS, 3_600);
    assert_eq!(SMALL_CELL_FLOOR, 5);

    for (variant, text) in [
        (Category::Sync, "sync"),
        (Category::Share, "share"),
        (Category::Auth, "auth"),
        (Category::Storage, "storage"),
        (Category::Render, "render"),
        (Category::Network, "network"),
        (Category::Update, "update"),
        (Category::Other, "other"),
    ] {
        assert_eq!(variant.as_str(), text);
        assert_eq!(Category::parse(text), Some(variant));
    }
    assert_eq!(Category::parse("SYNC"), None);

    for (variant, text) in [
        (Outcome::Ok, "ok"),
        (Outcome::Refused, "refused"),
        (Outcome::Error, "error"),
        (Outcome::Timeout, "timeout"),
        (Outcome::Cancelled, "cancelled"),
    ] {
        assert_eq!(variant.as_str(), text);
        assert_eq!(Outcome::parse(text), Some(variant));
    }
    assert_eq!(Outcome::parse("unknown"), None);

    for (variant, text) in [
        (EvidenceSource::Local, "local"),
        (EvidenceSource::Peer, "peer"),
        (EvidenceSource::Server, "server"),
        (EvidenceSource::SelfTest, "self-test"),
    ] {
        assert_eq!(variant.as_str(), text);
        assert_eq!(EvidenceSource::parse(text), Some(variant));
    }
    assert_eq!(EvidenceSource::parse("self_test"), None);
}

#[test]
fn hour_bucketing_aligns_down_to_bucket_boundary() {
    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(3_599), 0);
    assert_eq!(bucket(3_600), 3_600);
    assert_eq!(bucket(7_199), 3_600);
    assert_eq!(bucket(7_200), 7_200);
}

#[test]
fn from_record_drops_non_allowlisted_keys_and_omits_absent_time_bucket() {
    let mut rec = base_record();
    rec.insert("z_secret_path".to_owned(), "/home/alice/doc".to_owned());
    rec.insert("a_bearer_grant".to_owned(), "grant-xyz".to_owned());

    let counts = DiagnosticCounts {
        attempts: 5,
        admitted: 4,
        fuel: 1_200,
        bytes_sent: 512,
        bytes_decoded: 1_024,
    };

    let built = DiagnosticEnvelope::from_record(&rec, counts);
    assert!(built.is_ok());
    if let Ok(built) = built {
        assert_eq!(
            built.dropped,
            vec!["a_bearer_grant".to_owned(), "z_secret_path".to_owned()]
        );
        assert_eq!(built.envelope.category, Category::Sync);
        assert_eq!(built.envelope.capability_class, "store.v1");
        assert_eq!(built.envelope.app_version, (2, 4, 10));
        assert_eq!(built.envelope.outcome, Outcome::Ok);
        assert_eq!(built.envelope.evidence, EvidenceSource::Local);
        assert_eq!(built.envelope.time_bucket, None);
        assert_eq!(built.envelope.counts, counts);

        let exported = built.envelope.to_json();
        assert!(exported.get("time_bucket").is_none());
        assert_eq!(exported["app_version"], "2.4.10");
        assert_eq!(exported["counts"]["fuel"], 1_200);
        let serialized = exported.to_string();
        assert!(!serialized.contains("/home/alice/doc"));
        assert!(!serialized.contains("grant-xyz"));
    }
}

#[test]
fn from_record_validates_missing_invalid_and_token_like_fields() {
    // Missing or empty allowlisted field.
    let mut empty_class = base_record();
    empty_class.insert("capability_class".to_owned(), String::new());
    assert_eq!(
        DiagnosticEnvelope::from_record(&empty_class, DiagnosticCounts::default()),
        Err(EnvelopeError::Missing("capability_class"))
    );
    assert_eq!(
        EnvelopeError::Missing("capability_class").to_string(),
        "allowlisted field capability_class is missing or empty"
    );

    // 24+ char alphanumeric/underscore/dash value triggers TokenLike refusal.
    let mut token_rec = base_record();
    token_rec.insert(
        "capability_class".to_owned(),
        "abcd1234efgh5678ijkl9012".to_owned(),
    );
    assert_eq!(
        DiagnosticEnvelope::from_record(&token_rec, DiagnosticCounts::default()),
        Err(EnvelopeError::TokenLike("capability_class"))
    );
    assert_eq!(
        EnvelopeError::TokenLike("capability_class").to_string(),
        "field capability_class looks like a secret token"
    );

    // 33-char capability class (even with dots so not token-like) fails length check.
    let mut long_class = base_record();
    long_class.insert(
        "capability_class".to_owned(),
        "a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.q".to_owned(),
    );
    assert_eq!(
        DiagnosticEnvelope::from_record(&long_class, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("capability_class"))
    );
    assert_eq!(
        EnvelopeError::Invalid("capability_class").to_string(),
        "field capability_class is outside its vocabulary"
    );

    // Invalid timestamp fails with Invalid("timestamp").
    let mut bad_ts = base_record();
    bad_ts.insert("timestamp".to_owned(), "-42".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_ts, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("timestamp"))
    );
}

#[test]
fn aggregate_applies_floor_strictly_across_categories_and_outcomes() {
    let make = |category: Category, outcome: Outcome| DiagnosticEnvelope {
        category,
        capability_class: "sync".to_owned(),
        app_version: (1, 0, 0),
        outcome,
        evidence: EvidenceSource::Server,
        time_bucket: Some(3_600),
        counts: DiagnosticCounts::default(),
    };

    let mut batch = Vec::new();
    for _ in 0..5 {
        batch.push(make(Category::Sync, Outcome::Ok));
    }
    for _ in 0..4 {
        batch.push(make(Category::Auth, Outcome::Refused));
    }
    for _ in 0..7 {
        batch.push(make(Category::Network, Outcome::Timeout));
    }

    let agg = aggregate(&batch, SMALL_CELL_FLOOR);
    assert_eq!(agg.len(), 2);
    assert_eq!(agg.get(&(Category::Sync, Outcome::Ok)), Some(&5));
    assert_eq!(agg.get(&(Category::Network, Outcome::Timeout)), Some(&7));
    assert_eq!(agg.get(&(Category::Auth, Outcome::Refused)), None);
}

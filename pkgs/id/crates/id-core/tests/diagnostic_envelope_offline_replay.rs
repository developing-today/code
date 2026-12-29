//! Offline-replay verification tests for `id_core::diagnostic_envelope`.
//!
//! Covers allowlist stripping, token-like rejection boundaries, hour-bucketing
//! determinism and clock-skew edges, `SMALL_CELL_FLOOR` suppression, and
//! deterministic JSON export without I/O or wall-clock reads.

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn valid_record() -> BTreeMap<String, String> {
    let mut rec = BTreeMap::new();
    rec.insert("operation_category".to_owned(), "sync".to_owned());
    rec.insert("capability_class".to_owned(), "store.v1".to_owned());
    rec.insert("app_version".to_owned(), "1.4.2".to_owned());
    rec.insert("outcome".to_owned(), "ok".to_owned());
    rec.insert("evidence_source".to_owned(), "local".to_owned());
    rec.insert("timestamp".to_owned(), "1735251336".to_owned());
    rec
}

fn sample_counts() -> DiagnosticCounts {
    DiagnosticCounts {
        attempts: 10,
        admitted: 8,
        fuel: 4_096,
        bytes_sent: 1_024,
        bytes_decoded: 2_048,
    }
}

#[test]
fn offline_replay_strips_non_allowlisted_fields_and_reports_names_only() {
    let mut rec = valid_record();
    rec.insert(
        "bearer_grant".to_owned(),
        "secret-value-not-exported".to_owned(),
    );
    rec.insert("resource_name".to_owned(), "/private/doc.md".to_owned());

    let built = DiagnosticEnvelope::from_record(&rec, sample_counts());
    assert!(built.is_ok());
    if let Ok(built) = built {
        assert_eq!(
            built.dropped,
            vec!["bearer_grant".to_owned(), "resource_name".to_owned()]
        );
        let exported = built.envelope.to_json();
        let serialized = exported.to_string();
        assert!(!serialized.contains("bearer_grant"));
        assert!(!serialized.contains("secret-value-not-exported"));
        assert!(!serialized.contains("/private/doc.md"));
        assert_eq!(built.envelope.time_bucket, Some(bucket(1_735_251_336)));
    }
}

#[test]
fn offline_replay_rejects_token_like_values_in_allowlisted_fields() {
    let token = "tok_0123456789abcdef_ABCDEF";
    assert!(token.len() >= 24);

    for field in ALLOWLIST {
        let mut rec = valid_record();
        rec.insert(field.to_owned(), token.to_owned());
        let err = DiagnosticEnvelope::from_record(&rec, sample_counts());
        assert_eq!(err, Err(EnvelopeError::TokenLike(field)));
    }
}

#[test]
fn offline_replay_rejects_missing_or_empty_allowlisted_fields() {
    for field in ALLOWLIST {
        let mut missing = valid_record();
        missing.remove(field);
        assert_eq!(
            DiagnosticEnvelope::from_record(&missing, sample_counts()),
            Err(EnvelopeError::Missing(field))
        );

        let mut empty = valid_record();
        empty.insert(field.to_owned(), String::new());
        assert_eq!(
            DiagnosticEnvelope::from_record(&empty, sample_counts()),
            Err(EnvelopeError::Missing(field))
        );
    }
}

#[test]
fn offline_replay_bucket_is_idempotent_and_handles_boundary_timestamps() {
    let exact_hour = BUCKET_SECS * 1_000;
    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(BUCKET_SECS - 1), 0);
    assert_eq!(bucket(exact_hour), exact_hour);
    assert_eq!(bucket(exact_hour + BUCKET_SECS - 1), exact_hour);
    assert_eq!(bucket(bucket(1_735_251_336)), bucket(1_735_251_336));

    let max_bucket = bucket(u64::MAX);
    assert_eq!(max_bucket % BUCKET_SECS, 0);
    assert!(u64::MAX - max_bucket < BUCKET_SECS);
}

#[test]
fn offline_replay_rejects_malformed_timestamp_and_version_shapes() {
    let mut bad_ts = valid_record();
    bad_ts.insert("timestamp".to_owned(), "-1".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_ts, sample_counts()),
        Err(EnvelopeError::Invalid("timestamp"))
    );

    for bad_ver in ["1.2", "1.2.3.4", "1.2.3-beta", "v1.2.3", "1..3"] {
        let mut rec = valid_record();
        rec.insert("app_version".to_owned(), bad_ver.to_owned());
        assert_eq!(
            DiagnosticEnvelope::from_record(&rec, sample_counts()),
            Err(EnvelopeError::Invalid("app_version"))
        );
    }
}

#[test]
fn offline_replay_aggregate_enforces_small_cell_floor_deterministically() {
    let env_sync_ok = DiagnosticEnvelope {
        category: Category::Sync,
        capability_class: "store".to_owned(),
        app_version: (1, 0, 0),
        outcome: Outcome::Ok,
        evidence: EvidenceSource::Local,
        time_bucket: Some(bucket(1_735_251_336)),
        counts: DiagnosticCounts::default(),
    };
    let env_auth_refused = DiagnosticEnvelope {
        category: Category::Auth,
        capability_class: "caps".to_owned(),
        app_version: (1, 0, 0),
        outcome: Outcome::Refused,
        evidence: EvidenceSource::Server,
        time_bucket: Some(bucket(1_735_251_336)),
        counts: DiagnosticCounts::default(),
    };

    let mut batch = Vec::new();
    for _ in 0..SMALL_CELL_FLOOR {
        batch.push(env_sync_ok.clone());
    }
    for _ in 0..(SMALL_CELL_FLOOR - 1) {
        batch.push(env_auth_refused.clone());
    }

    let agg = aggregate(&batch, SMALL_CELL_FLOOR);
    assert_eq!(
        agg.get(&(Category::Sync, Outcome::Ok)),
        Some(&SMALL_CELL_FLOOR)
    );
    assert_eq!(agg.get(&(Category::Auth, Outcome::Refused)), None);
    assert_eq!(agg.len(), 1);
}

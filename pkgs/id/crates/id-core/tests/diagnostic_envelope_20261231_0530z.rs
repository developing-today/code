//! Contract tests for `id_core::diagnostic_envelope` (#22119).

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn base_record() -> BTreeMap<String, String> {
    [
        ("operation_category", "sync"),
        ("capability_class", "store.v1"),
        ("app_version", "1.4.2"),
        ("outcome", "ok"),
        ("evidence_source", "local"),
    ]
    .into_iter()
    .map(|(k, v)| (String::from(k), String::from(v)))
    .collect()
}

#[test]
fn from_record_drops_non_allowlisted_fields_buckets_time_and_exports_json()
-> Result<(), EnvelopeError> {
    assert_eq!(ALLOWLIST.len(), 5);
    assert_eq!(BUCKET_SECS, 3_600);
    assert_eq!(bucket(7_259), 7_200);

    let mut rec = base_record();
    rec.insert(String::from("timestamp"), String::from("7259"));
    rec.insert(String::from("bearer_grant"), String::from("secret-grant"));
    rec.insert(String::from("resource_name"), String::from("/private/doc"));

    let counts = DiagnosticCounts {
        attempts: 4,
        admitted: 3,
        fuel: 120,
        bytes_sent: 2_048,
        bytes_decoded: 1_024,
    };

    let built = DiagnosticEnvelope::from_record(&rec, counts)?;
    assert_eq!(built.envelope.category, Category::Sync);
    assert_eq!(built.envelope.capability_class, "store.v1");
    assert_eq!(built.envelope.app_version, (1, 4, 2));
    assert_eq!(built.envelope.outcome, Outcome::Ok);
    assert_eq!(built.envelope.evidence, EvidenceSource::Local);
    assert_eq!(built.envelope.time_bucket, Some(7_200));
    assert_eq!(built.envelope.counts, counts);
    assert_eq!(
        built.dropped,
        vec![String::from("bearer_grant"), String::from("resource_name")]
    );

    let exported = built.envelope.to_json();
    assert_eq!(
        exported.get("operation_category").and_then(|v| v.as_str()),
        Some("sync")
    );
    assert_eq!(
        exported.get("app_version").and_then(|v| v.as_str()),
        Some("1.4.2")
    );
    assert_eq!(
        exported.get("time_bucket").and_then(|v| v.as_u64()),
        Some(7_200)
    );
    assert!(exported.get("bearer_grant").is_none());
    assert!(exported.get("resource_name").is_none());
    assert_eq!(
        exported
            .get("counts")
            .and_then(|c| c.get("admitted"))
            .and_then(|v| v.as_u64()),
        Some(3)
    );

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

    let mut bad_ver = base_record();
    bad_ver.insert(String::from("app_version"), String::from("1.2"));
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_ver, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("app_version"))
    );

    let mut bad_class = base_record();
    bad_class.insert(String::from("capability_class"), String::from("UpperCase"));
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_class, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("capability_class"))
    );

    // 24+ alphanumeric/underscore/hyphen chars in an allowlisted field are refused as TokenLike.
    let mut token = base_record();
    token.insert(
        String::from("capability_class"),
        String::from("abcd1234efgh5678ijkl9012"),
    );
    assert_eq!(
        DiagnosticEnvelope::from_record(&token, DiagnosticCounts::default()),
        Err(EnvelopeError::TokenLike("capability_class"))
    );
}

#[test]
fn aggregate_suppresses_small_cells_below_floor() -> Result<(), EnvelopeError> {
    let mut envelopes = Vec::new();
    for _ in 0..SMALL_CELL_FLOOR {
        envelopes.push(
            DiagnosticEnvelope::from_record(&base_record(), DiagnosticCounts::default())?.envelope,
        );
    }

    let mut rare = base_record();
    rare.insert(String::from("outcome"), String::from("timeout"));
    for _ in 0..(SMALL_CELL_FLOOR - 1) {
        envelopes
            .push(DiagnosticEnvelope::from_record(&rare, DiagnosticCounts::default())?.envelope);
    }

    let agg = aggregate(&envelopes, SMALL_CELL_FLOOR);
    assert_eq!(
        agg.get(&(Category::Sync, Outcome::Ok)),
        Some(&SMALL_CELL_FLOOR)
    );
    assert!(!agg.contains_key(&(Category::Sync, Outcome::Timeout)));
    assert_eq!(agg.len(), 1);
    Ok(())
}

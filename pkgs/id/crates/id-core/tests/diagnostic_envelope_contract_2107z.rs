//! Allowlisted diagnostic envelope contract and privacy-floor tests.
//!
//! Covers `id_core::diagnostic_envelope`: closed vocabularies, hour bucketing,
//! allowlist dropping (names only, never values), token-like value refusal,
//! JSON export shape, and `SMALL_CELL_FLOOR` suppression in `aggregate`.

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn base_record() -> BTreeMap<String, String> {
    [
        ("operation_category", "sync"),
        ("capability_class", "store.read-v1"),
        ("app_version", "2.4.1"),
        ("outcome", "ok"),
        ("evidence_source", "local"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

#[test]
fn vocabulary_enums_roundtrip_and_reject_unknown_words() {
    let categories = [
        Category::Sync,
        Category::Share,
        Category::Auth,
        Category::Storage,
        Category::Render,
        Category::Network,
        Category::Update,
        Category::Other,
    ];
    for c in categories {
        assert_eq!(Category::parse(c.as_str()), Some(c));
    }
    assert_eq!(Category::parse("unknown"), None);

    let outcomes = [
        Outcome::Ok,
        Outcome::Refused,
        Outcome::Error,
        Outcome::Timeout,
        Outcome::Cancelled,
    ];
    for o in outcomes {
        assert_eq!(Outcome::parse(o.as_str()), Some(o));
    }
    assert_eq!(Outcome::parse("panic"), None);

    let sources = [
        EvidenceSource::Local,
        EvidenceSource::Peer,
        EvidenceSource::Server,
        EvidenceSource::SelfTest,
    ];
    for s in sources {
        assert_eq!(EvidenceSource::parse(s.as_str()), Some(s));
    }
    assert_eq!(EvidenceSource::parse("remote"), None);
}

#[test]
fn hour_bucketing_aligns_and_is_idempotent() {
    assert_eq!(BUCKET_SECS, 3_600);
    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(3_599), 0);
    assert_eq!(bucket(3_600), 3_600);
    let ts = 1_766_869_255;
    let b = bucket(ts);
    assert_eq!(b % BUCKET_SECS, 0);
    assert!(b <= ts && ts - b < BUCKET_SECS);
    assert_eq!(bucket(b), b);
}

#[test]
fn from_record_drops_non_allowlisted_keys_in_sorted_order_and_buckets_timestamp() {
    let mut rec = base_record();
    rec.insert("timestamp".to_owned(), "1766869255".to_owned());
    rec.insert("z_bearer_grant".to_owned(), "secret-token-value".to_owned());
    rec.insert("a_resource_name".to_owned(), "private-doc".to_owned());

    let counts = DiagnosticCounts {
        attempts: 3,
        admitted: 2,
        fuel: 420,
        bytes_sent: 128,
        bytes_decoded: 256,
    };

    let built = match DiagnosticEnvelope::from_record(&rec, counts) {
        Ok(b) => b,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "expected valid envelope");
            return;
        }
    };

    assert_eq!(
        built.dropped,
        vec!["a_resource_name".to_owned(), "z_bearer_grant".to_owned()]
    );
    assert_eq!(built.envelope.category, Category::Sync);
    assert_eq!(built.envelope.capability_class, "store.read-v1");
    assert_eq!(built.envelope.app_version, (2, 4, 1));
    assert_eq!(built.envelope.outcome, Outcome::Ok);
    assert_eq!(built.envelope.evidence, EvidenceSource::Local);
    assert_eq!(built.envelope.time_bucket, Some(bucket(1_766_869_255)));
    assert_eq!(built.envelope.counts, counts);

    let json = built.envelope.to_json();
    let Some(obj) = json.as_object() else {
        assert!(json.is_object(), "to_json must return a JSON object");
        return;
    };
    for key in ALLOWLIST {
        assert!(obj.contains_key(key), "missing allowlisted key {key}");
    }
    assert!(obj.contains_key("time_bucket"));
    assert!(obj.contains_key("counts"));
    assert!(!obj.contains_key("z_bearer_grant"));
    assert!(!obj.contains_key("a_resource_name"));
}

#[test]
fn from_record_refuses_missing_invalid_and_token_like_fields() {
    for &field in &ALLOWLIST {
        let mut rec = base_record();
        rec.remove(field);
        assert_eq!(
            DiagnosticEnvelope::from_record(&rec, DiagnosticCounts::default()),
            Err(EnvelopeError::Missing(field))
        );

        let mut empty = base_record();
        empty.insert(field.to_owned(), String::new());
        assert_eq!(
            DiagnosticEnvelope::from_record(&empty, DiagnosticCounts::default()),
            Err(EnvelopeError::Missing(field))
        );
    }

    let mut bad_cap = base_record();
    bad_cap.insert("capability_class".to_owned(), "UPPER_CASE".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_cap, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("capability_class"))
    );

    let mut bad_ver = base_record();
    bad_ver.insert("app_version".to_owned(), "1.2".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_ver, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("app_version"))
    );

    let mut bad_ts = base_record();
    bad_ts.insert("timestamp".to_owned(), "not-a-timestamp".to_owned());
    assert_eq!(
        DiagnosticEnvelope::from_record(&bad_ts, DiagnosticCounts::default()),
        Err(EnvelopeError::Invalid("timestamp"))
    );

    let mut token_in_cap = base_record();
    token_in_cap.insert(
        "capability_class".to_owned(),
        "abcdefghijklmnopqrstuvwx".to_owned(),
    );
    assert_eq!(
        DiagnosticEnvelope::from_record(&token_in_cap, DiagnosticCounts::default()),
        Err(EnvelopeError::TokenLike("capability_class"))
    );
}

#[test]
fn aggregate_suppresses_cells_below_small_cell_floor_and_retains_at_floor() {
    let mut envelopes = Vec::new();
    let base_env = DiagnosticEnvelope {
        category: Category::Render,
        capability_class: "ui".to_owned(),
        app_version: (1, 0, 0),
        outcome: Outcome::Ok,
        evidence: EvidenceSource::Local,
        time_bucket: None,
        counts: DiagnosticCounts::default(),
    };

    for _ in 0..SMALL_CELL_FLOOR {
        envelopes.push(base_env.clone());
    }
    let rare_env = DiagnosticEnvelope {
        outcome: Outcome::Timeout,
        ..base_env
    };
    for _ in 0..(SMALL_CELL_FLOOR - 1) {
        envelopes.push(rare_env.clone());
    }

    let agg = aggregate(&envelopes, SMALL_CELL_FLOOR);
    assert_eq!(
        agg.get(&(Category::Render, Outcome::Ok)),
        Some(&SMALL_CELL_FLOOR)
    );
    assert_eq!(agg.get(&(Category::Render, Outcome::Timeout)), None);
    assert_eq!(agg.len(), 1);
}

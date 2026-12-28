//! Spec-derived test table: `diagnostic_envelope` allowlist and aggregation (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/diagnostic_envelope.rs`:
//! - Only the 5 fields in `ALLOWLIST` (`operation_category`, `capability_class`,
//!   `app_version`, `outcome`, `evidence_source`) plus optional hour-bucketed
//!   `timestamp` (`BUCKET_SECS = 3_600`) and separate `DiagnosticCounts` may enter
//!   a `DiagnosticEnvelope`.
//! - Any off-allowlist key (other than `timestamp`) is dropped and returned by name
//!   in sorted `Built::dropped` without its value entering `to_json()`.
//! - Missing or empty allowlisted fields fail with `EnvelopeError::Missing(name)`.
//! - Any allowlisted field value of length >= 24 made solely of ASCII alphanumerics,
//!   `_`, or `-` fails with `EnvelopeError::TokenLike(name)` before vocabulary checks.
//! - `capability_class` accepts 1..=32 bytes from `[a-z0-9-.]`; `app_version`
//!   accepts strict `major.minor.patch` unsigned decimal triples.
//! - `aggregate(envelopes, floor)` counts by `(Category, Outcome)` and suppresses
//!   every cell with count `< floor` (default floor constant `SMALL_CELL_FLOOR = 5`).
//!
//! Coverage statement: covers vocabulary round-trips, `bucket` arithmetic, allowlist
//! drop/redaction refusal semantics, field validation, JSON export shape, and
//! small-cell suppression boundaries.

use std::collections::BTreeMap;

use id_core::diagnostic_envelope::{
    ALLOWLIST, BUCKET_SECS, Category, DiagnosticCounts, DiagnosticEnvelope, EnvelopeError,
    EvidenceSource, Outcome, SMALL_CELL_FLOOR, aggregate, bucket,
};

fn base_record(overrides: &[(&str, &str)], remove: &[&str]) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = [
        ("operation_category", "sync"),
        ("capability_class", "store"),
        ("app_version", "1.2.3"),
        ("outcome", "ok"),
        ("evidence_source", "local"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    for key in remove {
        map.remove(*key);
    }
    for (key, value) in overrides {
        map.insert((*key).to_owned(), (*value).to_owned());
    }
    map
}

#[test]
fn spec_table_constants_and_vocabulary_roundtrip() {
    assert_eq!(
        ALLOWLIST,
        [
            "operation_category",
            "capability_class",
            "app_version",
            "outcome",
            "evidence_source",
        ]
    );
    assert_eq!(SMALL_CELL_FLOOR, 5);
    assert_eq!(BUCKET_SECS, 3_600);

    let categories: [(Category, &str); 8] = [
        (Category::Sync, "sync"),
        (Category::Share, "share"),
        (Category::Auth, "auth"),
        (Category::Storage, "storage"),
        (Category::Render, "render"),
        (Category::Network, "network"),
        (Category::Update, "update"),
        (Category::Other, "other"),
    ];
    for (variant, text) in categories {
        assert_eq!(variant.as_str(), text);
        assert_eq!(Category::parse(text), Some(variant));
    }
    assert_eq!(Category::parse("SYNC"), None);
    assert_eq!(Category::parse(""), None);

    let outcomes: [(Outcome, &str); 5] = [
        (Outcome::Ok, "ok"),
        (Outcome::Refused, "refused"),
        (Outcome::Error, "error"),
        (Outcome::Timeout, "timeout"),
        (Outcome::Cancelled, "cancelled"),
    ];
    for (variant, text) in outcomes {
        assert_eq!(variant.as_str(), text);
        assert_eq!(Outcome::parse(text), Some(variant));
    }
    assert_eq!(Outcome::parse("failed"), None);

    let sources: [(EvidenceSource, &str); 4] = [
        (EvidenceSource::Local, "local"),
        (EvidenceSource::Peer, "peer"),
        (EvidenceSource::Server, "server"),
        (EvidenceSource::SelfTest, "self-test"),
    ];
    for (variant, text) in sources {
        assert_eq!(variant.as_str(), text);
        assert_eq!(EvidenceSource::parse(text), Some(variant));
    }
    assert_eq!(EvidenceSource::parse("self_test"), None);
}

#[test]
fn spec_table_bucket_hour_floor() {
    let cases: [(u64, u64); 5] = [
        (0, 0),
        (1, 0),
        (3_599, 0),
        (3_600, 3_600),
        (1_760_003_599, 1_760_000_400),
    ];
    for (input, expected) in cases {
        assert_eq!(bucket(input), expected, "bucket({input})");
    }
}

#[test]
fn spec_table_from_record_rejections() {
    let cases: [(&str, &[(&str, &str)], &[&str], EnvelopeError); 13] = [
        (
            "missing_category",
            &[],
            &["operation_category"],
            EnvelopeError::Missing("operation_category"),
        ),
        (
            "empty_capability_class",
            &[("capability_class", "")],
            &[],
            EnvelopeError::Missing("capability_class"),
        ),
        (
            "invalid_category",
            &[("operation_category", "billing")],
            &[],
            EnvelopeError::Invalid("operation_category"),
        ),
        (
            "uppercase_capability_class",
            &[("capability_class", "Store")],
            &[],
            EnvelopeError::Invalid("capability_class"),
        ),
        (
            "underscore_capability_class",
            &[("capability_class", "store_v1")],
            &[],
            EnvelopeError::Invalid("capability_class"),
        ),
        (
            "overlong_capability_class_with_dot",
            &[("capability_class", "a.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")],
            &[],
            EnvelopeError::Invalid("capability_class"),
        ),
        (
            "token_like_24_char_capability_class",
            &[("capability_class", "abcdefghijklmnopqrstuvwx")],
            &[],
            EnvelopeError::TokenLike("capability_class"),
        ),
        (
            "token_like_24_char_outcome",
            &[("outcome", "tok_0123456789abcdefghij")],
            &[],
            EnvelopeError::TokenLike("outcome"),
        ),
        (
            "version_two_parts",
            &[("app_version", "1.2")],
            &[],
            EnvelopeError::Invalid("app_version"),
        ),
        (
            "version_with_prefix",
            &[("app_version", "v1.2.3")],
            &[],
            EnvelopeError::Invalid("app_version"),
        ),
        (
            "invalid_outcome",
            &[("outcome", "retry")],
            &[],
            EnvelopeError::Invalid("outcome"),
        ),
        (
            "invalid_evidence_source",
            &[("evidence_source", "client")],
            &[],
            EnvelopeError::Invalid("evidence_source"),
        ),
        (
            "non_numeric_timestamp",
            &[("timestamp", "2026-12-28T00:00:00Z")],
            &[],
            EnvelopeError::Invalid("timestamp"),
        ),
    ];

    for (name, overrides, remove, expected) in cases {
        let rec = base_record(overrides, remove);
        let result = DiagnosticEnvelope::from_record(&rec, DiagnosticCounts::default());
        assert_eq!(result, Err(expected), "case {name}");
    }
}

#[test]
fn spec_table_from_record_dropped_keys_and_json_export() -> Result<(), EnvelopeError> {
    let counts = DiagnosticCounts {
        attempts: 4,
        admitted: 3,
        fuel: 500,
        bytes_sent: 1024,
        bytes_decoded: 2048,
    };
    let rec = base_record(
        &[
            ("capability_class", "a.bbbbbbbbbbbbbbbbbbbbbb"),
            ("timestamp", "7250"),
            ("z_secret", "bearer-999"),
            ("a_payload", "raw-user-data"),
        ],
        &[],
    );
    let built = DiagnosticEnvelope::from_record(&rec, counts)?;
    assert_eq!(
        built.dropped,
        vec!["a_payload".to_owned(), "z_secret".to_owned()]
    );
    assert_eq!(built.envelope.time_bucket, Some(7_200));
    assert_eq!(built.envelope.app_version, (1, 2, 3));

    let json = built.envelope.to_json();
    assert_eq!(json["operation_category"], "sync");
    assert_eq!(json["capability_class"], "a.bbbbbbbbbbbbbbbbbbbbbb");
    assert_eq!(json["app_version"], "1.2.3");
    assert_eq!(json["outcome"], "ok");
    assert_eq!(json["evidence_source"], "local");
    assert_eq!(json["time_bucket"], 7_200);
    assert_eq!(json["counts"]["attempts"], 4);
    assert_eq!(json["counts"]["admitted"], 3);
    assert_eq!(json["counts"]["fuel"], 500);
    assert_eq!(json["counts"]["bytes_sent"], 1024);
    assert_eq!(json["counts"]["bytes_decoded"], 2048);
    assert!(json.get("a_payload").is_none());
    assert!(json.get("z_secret").is_none());

    let no_ts = DiagnosticEnvelope::from_record(&base_record(&[], &[]), counts)?;
    assert_eq!(no_ts.envelope.time_bucket, None);
    assert!(no_ts.envelope.to_json().get("time_bucket").is_none());
    Ok(())
}

#[test]
fn spec_table_aggregate_small_cell_suppression() -> Result<(), EnvelopeError> {
    let make = |cat: &str, out: &str| -> Result<DiagnosticEnvelope, EnvelopeError> {
        let rec = base_record(&[("operation_category", cat), ("outcome", out)], &[]);
        Ok(DiagnosticEnvelope::from_record(&rec, DiagnosticCounts::default())?.envelope)
    };

    let mut envelopes = Vec::new();
    for _ in 0..5 {
        envelopes.push(make("sync", "ok")?);
    }
    for _ in 0..4 {
        envelopes.push(make("share", "refused")?);
    }
    envelopes.push(make("auth", "timeout")?);

    let at_default = aggregate(&envelopes, SMALL_CELL_FLOOR);
    assert_eq!(at_default.len(), 1);
    assert_eq!(at_default.get(&(Category::Sync, Outcome::Ok)), Some(&5));
    assert_eq!(at_default.get(&(Category::Share, Outcome::Refused)), None);
    assert_eq!(at_default.get(&(Category::Auth, Outcome::Timeout)), None);

    let at_four = aggregate(&envelopes, 4);
    assert_eq!(at_four.len(), 2);
    assert_eq!(at_four.get(&(Category::Sync, Outcome::Ok)), Some(&5));
    assert_eq!(at_four.get(&(Category::Share, Outcome::Refused)), Some(&4));
    assert_eq!(at_four.get(&(Category::Auth, Outcome::Timeout)), None);
    Ok(())
}

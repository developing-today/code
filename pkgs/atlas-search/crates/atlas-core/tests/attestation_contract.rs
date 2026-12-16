//! Contract tests for `atlas_core::attestation`.

use atlas_core::attestation::{
    BatchOutcome, DigestSet, ENVELOPE_PAYLOAD_TYPE, PREDICATE_TYPE, STATEMENT_TYPE,
};

#[test]
fn attestation_type_constants() {
    assert_eq!(STATEMENT_TYPE, "https://in-toto.io/Statement/v1");
    assert_eq!(PREDICATE_TYPE, "https://atlas.local/ingestBatch/v1");
    assert_eq!(ENVELOPE_PAYLOAD_TYPE, "application/vnd.in-toto+json");
}

#[test]
fn batch_outcome_names_and_serde_roundtrip() {
    let cases = [
        (BatchOutcome::Published, "published"),
        (BatchOutcome::Rejected, "rejected"),
        (BatchOutcome::Quarantined, "quarantined"),
    ];
    for (outcome, expected) in cases {
        assert_eq!(outcome.name(), expected);
        let serialized = serde_json::to_string(&outcome).expect("serialize");
        assert_eq!(serialized, format!("\"{expected}\""));
        let decoded: BatchOutcome = serde_json::from_str(&serialized).expect("deserialize");
        assert_eq!(decoded, outcome);
    }
}

#[test]
fn digest_set_accepts_valid_sha256_and_rejects_malformed() {
    let valid_hex = "a".repeat(64);
    let ds = DigestSet::new(&valid_hex).expect("64 lowercase hex chars must succeed");
    let json = serde_json::to_value(&ds).expect("serialize digest set");
    assert_eq!(json["sha256"], valid_hex);

    assert!(DigestSet::new("not-a-sha256").is_err());
    assert!(DigestSet::new(&"A".repeat(64)).is_err());
    assert!(DigestSet::new(&"a".repeat(63)).is_err());
}

//! Property-based tests for `id_sync::old_bytes` import and derivation contract.
//!
//! Covers `verify_record`, `VerifiedRecord::{profile, digest, original, derive}`,
//! `DerivedView::derived_from`, tamper rejection, malformed/unknown profile refusal,
//! and `MAX_RECORD_BYTES` enforcement (`Refs #4406`, `Refs #25105`).

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn signed_artifact_json(
    key_bytes: [u8; 32],
    seq: u64,
    kind: &str,
    body: &str,
) -> Result<Vec<u8>, TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        "",
        kind,
        serde_json::json!({ "body": body }),
    )
    .map_err(|err| TestCaseError::fail(format!("SignedArtifact::sign failed: {err}")))?;
    serde_json::to_vec(&artifact)
        .map_err(|err| TestCaseError::fail(format!("serde_json::to_vec failed: {err}")))
}

proptest! {
    #[test]
    fn proptest_legacy_artifact_verify_preserves_bytes_digest_and_derivation(
        key_bytes in any::<[u8; 32]>(),
        seq in 1u64..100_000u64,
        kind in "[a-z][a-z0-9._-]{1,20}",
        body in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let bytes = signed_artifact_json(key_bytes, seq, &kind, &body)?;
        let dispatch = ProfileDispatch::default();

        let record = verify_record(&bytes, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("verify_record failed: {err}")))?;
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let derived = record
            .derive("audit-1121-json-value/v1", |profile, original| {
                if profile != RecordProfile::LegacyArtifactJson {
                    return Err("unexpected profile".to_owned());
                }
                serde_json::from_slice::<serde_json::Value>(original)
                    .map_err(|err| err.to_string())
            })
            .map_err(|err| TestCaseError::fail(format!("derive failed: {err}")))?;

        prop_assert!(derived.derived_from(&record));
        prop_assert_eq!(derived.source_digest, *record.digest());
        prop_assert_eq!(derived.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(derived.derivation, "audit-1121-json-value/v1");
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn proptest_derived_view_rejects_distinct_record(
        key_bytes in any::<[u8; 32]>(),
        seq_a in 1u64..50_000u64,
        seq_delta in 1u64..50_000u64,
        body in "[a-z0-9]{1,24}",
    ) {
        let bytes_a = signed_artifact_json(key_bytes, seq_a, "example.note", &body)?;
        let bytes_b = signed_artifact_json(key_bytes, seq_a + seq_delta, "example.note", &body)?;
        let dispatch = ProfileDispatch::default();

        let rec_a = verify_record(&bytes_a, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("verify rec_a failed: {err}")))?;
        let rec_b = verify_record(&bytes_b, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("verify rec_b failed: {err}")))?;
        prop_assert_ne!(rec_a.digest(), rec_b.digest());

        let view_a = rec_a
            .derive("len/v1", |_, orig| Ok::<usize, ()>(orig.len()))
            .map_err(|()| TestCaseError::fail("infallible derive failed"))?;
        prop_assert!(view_a.derived_from(&rec_a));
        prop_assert!(!view_a.derived_from(&rec_b));
    }

    #[test]
    fn proptest_tampered_artifact_body_fails_unverified(
        key_bytes in any::<[u8; 32]>(),
        seq in 1u64..100_000u64,
        suffix in "[a-z0-9]{2,16}",
    ) {
        let original_marker = format!("orig-{suffix}");
        let tampered_marker = format!("evil-{suffix}");
        let bytes = signed_artifact_json(key_bytes, seq, "example.note", &original_marker)?;
        let text = String::from_utf8(bytes)
            .map_err(|err| TestCaseError::fail(format!("artifact json not utf8: {err}")))?;
        let tampered = text.replacen(&original_marker, &tampered_marker, 1);

        let err = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(err, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn proptest_truncated_and_malformed_inputs_refused(
        key_bytes in any::<[u8; 32]>(),
        seq in 1u64..100_000u64,
        cut_ratio in 1usize..=4usize,
        cbor_tail in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let dispatch = ProfileDispatch::default();

        let mut bytes = signed_artifact_json(key_bytes, seq, "example.note", "payload")?;
        let keep = (bytes.len() / (cut_ratio + 1)).max(1);
        bytes.truncate(keep);
        prop_assert!(matches!(
            verify_record(&bytes, &dispatch),
            Err(OldBytesError::Malformed(_))
        ));

        let mut bad_cbor = vec![0xa0u8];
        bad_cbor.extend_from_slice(&cbor_tail);
        prop_assert!(matches!(
            verify_record(&bad_cbor, &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }
}

#[test]
fn oversized_and_unknown_profile_records_refused() {
    let dispatch = ProfileDispatch::default();
    assert!(matches!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(_))
    ));
    assert!(matches!(
        verify_record(b" {}", &dispatch),
        Err(OldBytesError::Profile(_))
    ));
    let oversized = vec![0x7bu8; MAX_RECORD_BYTES + 1];
    assert_eq!(verify_record(&oversized, &dispatch), Err(OldBytesError::TooLarge));
}

//! Property-based audit suite for `id_sync::old_bytes` (#4406, #25105).
//!
//! Covers:
//! - Legacy JSON `SignedArtifact` verification preserving profile, BLAKE3 digest, and exact original bytes
//! - `VerifiedRecord::derive` and `DerivedView::derived_from` source binding and error propagation
//! - Tampered payload refusal (`OldBytesError::Unverified`) and truncated JSON refusal (`OldBytesError::Malformed`)
//! - Empty and unknown leading-byte profile rejection (`OldBytesError::Profile`)
//! - `MAX_RECORD_BYTES` enforcement (`OldBytesError::TooLarge`) and malformed CBOR map-head rejection

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn sign_legacy_json(
    key_seed: &[u8; 32],
    seq: u64,
    kind: &str,
    title: &str,
) -> Result<Vec<u8>, TestCaseError> {
    let key = SigningKey::from_bytes(key_seed);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        "",
        kind,
        serde_json::json!({ "title": title }),
    )
    .map_err(|e| TestCaseError::fail(format!("SignedArtifact::sign failed: {e}")))?;
    serde_json::to_vec(&artifact)
        .map_err(|e| TestCaseError::fail(format!("serde_json::to_vec failed: {e}")))
}

proptest! {
    #[test]
    fn legacy_artifact_roundtrip_preserves_profile_digest_and_original(
        key_seed in any::<[u8; 32]>(),
        seq in 0u64..100_000,
        kind in "[a-z][a-z0-9._-]{0,16}",
        title in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let bytes = sign_legacy_json(&key_seed, seq, &kind, &title)?;
        let record = verify_record(&bytes, &ProfileDispatch::default())
            .map_err(|e| TestCaseError::fail(format!("verify_record failed: {e}")))?;

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(record.digest(), blake3::hash(&bytes).as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_views_bind_to_source_and_propagate_errors(
        key_seed in any::<[u8; 32]>(),
        seq_a in 0u64..50_000,
        seq_b in 50_001u64..100_000,
        title in "[a-zA-Z0-9_-]{1,20}",
    ) {
        let bytes_a = sign_legacy_json(&key_seed, seq_a, "example.note", &title)?;
        let bytes_b = sign_legacy_json(&key_seed, seq_b, "example.note", &title)?;
        let dispatch = ProfileDispatch::default();

        let rec_a = verify_record(&bytes_a, &dispatch)
            .map_err(|e| TestCaseError::fail(format!("verify_record A failed: {e}")))?;
        let rec_b = verify_record(&bytes_b, &dispatch)
            .map_err(|e| TestCaseError::fail(format!("verify_record B failed: {e}")))?;

        let view = rec_a
            .derive("audit-json-len/v1", |profile, original| -> Result<(RecordProfile, usize), &'static str> {
                Ok((profile, original.len()))
            })
            .map_err(|e| TestCaseError::fail(format!("derive failed: {e}")))?;

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.source_digest, *rec_a.digest());
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.derivation, "audit-json-len/v1");
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes_a.len()));
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());

        let err_res: Result<_, &'static str> = rec_a.derive("audit-fail/v1", |_, _| Err::<(), _>("boom"));
        prop_assert_eq!(err_res, Err("boom"));
    }

    #[test]
    fn tampered_legacy_artifact_is_refused_as_unverified(
        key_seed in any::<[u8; 32]>(),
        seq in 0u64..100_000,
        suffix_a in "[a-z0-9]{4,12}",
        suffix_b in "[a-z0-9]{4,12}",
    ) {
        prop_assume!(suffix_a != suffix_b);
        let title_a = format!("AUDIT_SENTINEL_{suffix_a}");
        let title_b = format!("AUDIT_SENTINEL_{suffix_b}");
        let bytes = sign_legacy_json(&key_seed, seq, "example.note", &title_a)?;
        let text = String::from_utf8(bytes)
            .map_err(|e| TestCaseError::fail(format!("utf8 failed: {e}")))?;
        let tampered = text.replacen(&title_a, &title_b, 1);

        let err = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        match err {
            Err(e @ OldBytesError::Unverified(_)) => {
                prop_assert!(!e.to_string().is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OldBytesError::Unverified, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn truncated_legacy_artifact_is_refused_as_malformed(
        key_seed in any::<[u8; 32]>(),
        seq in 0u64..10_000,
        cut_ratio in 1usize..99,
    ) {
        let bytes = sign_legacy_json(&key_seed, seq, "example.note", "truncation-test")?;
        let cut = (bytes.len().saturating_mul(cut_ratio) / 100)
            .max(1)
            .min(bytes.len().saturating_sub(1));
        let truncated = &bytes[..cut];

        let res = verify_record(truncated, &ProfileDispatch::default());
        match res {
            Err(e @ OldBytesError::Malformed(_)) => {
                prop_assert!(!e.to_string().is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OldBytesError::Malformed, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn empty_and_unknown_leading_bytes_fail_profile_detection(
        lead in any::<u8>().prop_filter("not JSON object or CBOR map", |&b| {
            b != b'{' && !(0xa0..=0xbf).contains(&b)
        }),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dispatch = ProfileDispatch::default();
        prop_assert!(matches!(
            verify_record(&[], &dispatch),
            Err(OldBytesError::Profile(_))
        ));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(lead);
        buf.extend_from_slice(&tail);
        match verify_record(&buf, &dispatch) {
            Err(e @ OldBytesError::Profile(_)) => {
                prop_assert!(!e.to_string().is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OldBytesError::Profile, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn malformed_cbor_map_head_is_refused_as_malformed(
        tail in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(0xa0);
        buf.extend_from_slice(&tail);

        let res = verify_record(&buf, &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Malformed(_))));
    }
}

#[test]
fn oversized_record_is_refused_with_too_large() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    let res = verify_record(&oversized, &ProfileDispatch::default());
    assert_eq!(res, Err(OldBytesError::TooLarge));
    if let Err(err) = res {
        assert!(err.to_string().contains(&MAX_RECORD_BYTES.to_string()));
    }
}

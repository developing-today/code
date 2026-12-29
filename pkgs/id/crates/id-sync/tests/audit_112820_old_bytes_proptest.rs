//! Property-based audit tests for `id_sync::old_bytes` (Refs #22976).

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn signed_artifact_json(seed: u8, seq: u64, title: &str) -> Result<Vec<u8>, String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        "",
        "example.audit",
        serde_json::json!({ "title": title }),
    )
    .map_err(|e| format!("{e}"))?;
    serde_json::to_vec(&artifact).map_err(|e| format!("{e}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_legacy_artifact_verifies_preserving_profile_digest_and_bytes(
        seed in 1u8..250,
        seq in any::<u64>(),
        title in "[a-zA-Z0-9_-]{1,32}",
    ) {
        let Ok(bytes) = signed_artifact_json(seed, seq, &title) else {
            return Err(TestCaseError::fail("signed_artifact_json failed"));
        };
        let dispatch = ProfileDispatch::default();
        let Ok(record) = verify_record(&bytes, &dispatch) else {
            return Err(TestCaseError::fail("verify_record rejected valid artifact"));
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let Ok(view) = record.derive("audit-len/v1", |profile, raw| {
            Result::<(RecordProfile, usize), ()>::Ok((profile, raw.len()))
        }) else {
            return Err(TestCaseError::fail("derive failed"));
        };
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.derivation, "audit-len/v1");
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.source_digest, *record.digest());
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes.len()));
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn prop_derived_view_distinguishes_distinct_records(
        seed in 1u8..250,
        seq_a in 0u64..100_000,
    ) {
        let seq_b = seq_a.saturating_add(1);
        let Ok(bytes_a) = signed_artifact_json(seed, seq_a, "alpha") else {
            return Err(TestCaseError::fail("bytes_a failed"));
        };
        let Ok(bytes_b) = signed_artifact_json(seed, seq_b, "alpha") else {
            return Err(TestCaseError::fail("bytes_b failed"));
        };
        let dispatch = ProfileDispatch::default();
        let Ok(rec_a) = verify_record(&bytes_a, &dispatch) else {
            return Err(TestCaseError::fail("rec_a failed"));
        };
        let Ok(rec_b) = verify_record(&bytes_b, &dispatch) else {
            return Err(TestCaseError::fail("rec_b failed"));
        };
        prop_assert_ne!(rec_a.digest(), rec_b.digest());

        let Ok(view_a) = rec_a.derive("id/v1", |_, raw| Result::<usize, ()>::Ok(raw.len())) else {
            return Err(TestCaseError::fail("view_a failed"));
        };
        prop_assert!(view_a.derived_from(&rec_a));
        prop_assert!(!view_a.derived_from(&rec_b));
    }

    #[test]
    fn prop_tampered_legacy_artifact_is_refused_as_unverified(
        seed in 1u8..250,
        seq in any::<u64>(),
    ) {
        let Ok(bytes) = signed_artifact_json(seed, seq, "original-value") else {
            return Err(TestCaseError::fail("signed_artifact_json failed"));
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Err(TestCaseError::fail("non-utf8 artifact json"));
        };
        let tampered = text.replace("original-value", "tampered-value");
        let res = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn prop_arbitrary_junk_bytes_refused_without_panic(
        raw in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let res = verify_record(&raw, &ProfileDispatch::default());
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_derive_propagates_user_error_without_mutating_record(
        seed in 1u8..250,
        err_code in any::<u32>(),
    ) {
        let Ok(bytes) = signed_artifact_json(seed, 7, "check") else {
            return Err(TestCaseError::fail("signed_artifact_json failed"));
        };
        let Ok(record) = verify_record(&bytes, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("verify_record failed"));
        };
        let failed = record.derive::<(), u32>("fail/v1", |_, _| Err(err_code));
        prop_assert_eq!(failed, Err(err_code));
        prop_assert_eq!(record.original(), bytes.as_slice());
    }
}

#[test]
fn boundary_too_large_and_error_display_messages() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES.saturating_add(1)];
    assert_eq!(
        verify_record(&oversized, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );

    let errors = [
        OldBytesError::TooLarge,
        OldBytesError::Malformed("bad syntax".to_owned()),
        OldBytesError::NotCanonical,
        OldBytesError::Unverified("bad sig".to_owned()),
    ];
    for err in errors {
        assert!(!format!("{err}").is_empty());
    }
}

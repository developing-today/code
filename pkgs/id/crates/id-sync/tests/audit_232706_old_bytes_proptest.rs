//! Property-based tests for `id_sync::old_bytes`.
//!
//! Covers `verify_record` legacy artifact verification, exact BLAKE3 digest
//! and original-byte preservation, `DerivedView::derived_from` source binding,
//! tamper/truncation refusal, and `MAX_RECORD_BYTES` enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

#[test]
fn oversized_record_is_rejected_with_too_large() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_legacy_artifact_verifies_preserves_bytes_and_binds_derived_views(
        seed in any::<[u8; 32]>(),
        timestamp in any::<u64>(),
        title in "[a-zA-Z0-9 _-]{1,32}",
        mut_idx in any::<usize>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let artifact = SignedArtifact::sign(
            &key,
            timestamp,
            "",
            "example.note",
            serde_json::json!({"title": title}),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();
        let dispatch = ProfileDispatch::default();

        let record = verify_record(&bytes, &dispatch).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let view = record
            .derive("test-len/v1", |profile, original| -> Result<usize, ()> {
                assert_eq!(profile, RecordProfile::LegacyArtifactJson);
                Ok(original.len())
            })
            .unwrap();
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.derivation, "test-len/v1");
        prop_assert_eq!(view.view, bytes.len());

        // A second distinct record must not claim ownership of `view`.
        let other_artifact = SignedArtifact::sign(
            &key,
            timestamp.wrapping_add(1),
            "",
            "example.note",
            serde_json::json!({"title": "distinct"}),
        )
        .unwrap();
        let other_bytes = serde_json::to_vec(&other_artifact).unwrap();
        let other_record = verify_record(&other_bytes, &dispatch).unwrap();
        prop_assert!(!view.derived_from(&other_record));

        // Flipping a byte inside the JSON object must never verify.
        let mut tampered = bytes;
        let idx = 1 + (mut_idx % (tampered.len() - 1));
        tampered[idx] ^= 0x01;
        prop_assert!(verify_record(&tampered, &dispatch).is_err());
    }

    #[test]
    fn arbitrary_small_buffers_never_panic_on_verify(
        buf in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let dispatch = ProfileDispatch::default();
        let res = verify_record(&buf, &dispatch);
        // Random short bytes cannot produce a valid Ed25519-signed record.
        prop_assert!(res.is_err());
    }
}

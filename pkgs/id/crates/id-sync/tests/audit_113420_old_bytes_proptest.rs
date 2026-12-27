#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::old_bytes`] (Run 127).
//!
//! Covers `verify_record` profile-first verification for legacy JSON
//! [`SignedArtifact`] records, BLAKE3 digest and original-byte immutability,
//! `VerifiedRecord::derive` / `DerivedView::derived_from` provenance binding,
//! and fail-closed rejection on oversized, empty, non-profile, truncated, and
//! tampered inputs.
//!
//! Refs #22976.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

#[test]
fn verify_record_rejects_oversized_input_before_profile_check() {
    let oversized = vec![0x7b_u8; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );
}

proptest! {
    #[test]
    fn legacy_artifact_verify_record_digest_immutability_and_derived_view(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..10_000,
        kind in "[a-z][a-z0-9.]{1,16}",
        title in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let artifact = SignedArtifact::sign(
            &key,
            seq,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();

        let dispatch = ProfileDispatch::default();
        let record = verify_record(&bytes, &dispatch).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Derived view binds source_digest, source_profile, and derivation label.
        let view = record
            .derive("audit-json-to-value/v1", |profile, orig| {
                if profile != RecordProfile::LegacyArtifactJson {
                    return Err("wrong profile");
                }
                serde_json::from_slice::<serde_json::Value>(orig).map_err(|_| "json error")
            })
            .unwrap();
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.derivation, "audit-json-to-value/v1");
        prop_assert_eq!(view.source_digest, *record.digest());
        prop_assert_eq!(view.source_profile, record.profile());
        prop_assert_eq!(record.original(), bytes.as_slice());

        // A distinct signed artifact does not match this derived view's provenance.
        let other = SignedArtifact::sign(
            &key,
            seq + 1,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let other_bytes = serde_json::to_vec(&other).unwrap();
        let other_record = verify_record(&other_bytes, &dispatch).unwrap();
        prop_assert!(!view.derived_from(&other_record));
    }

    #[test]
    fn verify_record_fail_closed_on_tamper_truncation_and_unknown_prefix(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..10_000,
        title in "[a-z]{4,16}",
        pad in "[ \t\n\r]{1,4}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let artifact = SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();
        let dispatch = ProfileDispatch::default();

        // Mutating a payload value while keeping valid JSON fails as Unverified.
        let mut json_val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if let Some(obj) = json_val.as_object_mut()
            && let Some(payload) = obj.get_mut("payload")
        {
            *payload = serde_json::json!({ "title": format!("{title}_tampered") });
        }
        let tampered = serde_json::to_vec(&json_val).unwrap();
        prop_assert!(matches!(
            verify_record(&tampered, &dispatch),
            Err(OldBytesError::Unverified(_))
        ));

        // Leading whitespace breaks profile dispatch (must open with '{').
        let mut padded = pad.into_bytes();
        padded.extend_from_slice(&bytes);
        prop_assert!(matches!(
            verify_record(&padded, &dispatch),
            Err(OldBytesError::Profile(_))
        ));

        // Truncating valid JSON bytes fails as Malformed.
        let half = &bytes[..bytes.len() / 2];
        prop_assert!(matches!(
            verify_record(half, &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }
}

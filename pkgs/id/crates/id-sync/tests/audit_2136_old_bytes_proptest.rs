//! Property-based tests for `id_sync::old_bytes` (Crate Audit 1A, Run 2136).
//!
//! Covers legacy signed-artifact verification preserving profile, BLAKE3 digest,
//! and exact original bytes, derived-view provenance checks, tamper/truncation
//! rejection, unknown-profile rejection, and `MAX_RECORD_BYTES` enforcement.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

#[test]
fn oversized_record_is_rejected_with_too_large() {
    let oversized = vec![0x7b_u8; MAX_RECORD_BYTES + 1];
    let err = verify_record(&oversized, &ProfileDispatch::default());
    assert_eq!(err, Err(OldBytesError::TooLarge));
}

#[test]
fn empty_and_leading_whitespace_records_are_rejected_as_profile_error() {
    let dispatch = ProfileDispatch::default();
    assert!(matches!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(_))
    ));
    assert!(matches!(
        verify_record(b" {}", &dispatch),
        Err(OldBytesError::Profile(_))
    ));
}

proptest! {
    #[test]
    fn signed_artifact_verifies_preserving_profile_digest_and_exact_bytes(
        key_seed in any::<[u8; 32]>(),
        version in 1u64..1_000,
        kind in "[a-z][a-z0-9._-]{0,20}",
        title in "[a-zA-Z0-9 _-]{1,36}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            version,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        ) else {
            return Err(TestCaseError::fail("SignedArtifact::sign failed"));
        };
        let Ok(bytes) = serde_json::to_vec(&artifact) else {
            return Err(TestCaseError::fail("serde_json::to_vec failed"));
        };

        let Ok(record) = verify_record(&bytes, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("verify_record rejected valid signed artifact"));
        };
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_view_matches_only_its_source_record_and_keeps_original_intact(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        title_a in "[a-zA-Z0-9]{1,20}",
        title_b in "[a-zA-Z0-9]{1,20}",
    ) {
        prop_assume!(seed_a != seed_b || title_a != title_b);
        let dispatch = ProfileDispatch::default();

        let Ok(art_a) = SignedArtifact::sign(
            &SigningKey::from_bytes(&seed_a),
            1,
            "",
            "audit.note",
            serde_json::json!({ "title": title_a }),
        ) else {
            return Err(TestCaseError::fail("sign A failed"));
        };
        let Ok(art_b) = SignedArtifact::sign(
            &SigningKey::from_bytes(&seed_b),
            1,
            "",
            "audit.note",
            serde_json::json!({ "title": title_b }),
        ) else {
            return Err(TestCaseError::fail("sign B failed"));
        };
        let Ok(bytes_a) = serde_json::to_vec(&art_a) else {
            return Err(TestCaseError::fail("encode A failed"));
        };
        let Ok(bytes_b) = serde_json::to_vec(&art_b) else {
            return Err(TestCaseError::fail("encode B failed"));
        };

        let Ok(rec_a) = verify_record(&bytes_a, &dispatch) else {
            return Err(TestCaseError::fail("verify A failed"));
        };
        let Ok(rec_b) = verify_record(&bytes_b, &dispatch) else {
            return Err(TestCaseError::fail("verify B failed"));
        };

        let Ok(view) = rec_a.derive("audit-json-len/v1", |profile, raw| -> Result<usize, ()> {
            if profile != RecordProfile::LegacyArtifactJson {
                return Err(());
            }
            Ok(raw.len())
        }) else {
            return Err(TestCaseError::fail("derive failed"));
        };

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.derivation, "audit-json-len/v1");
        prop_assert_eq!(view.view, bytes_a.len());
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());
    }

    #[test]
    fn tampered_payload_is_unverified_and_truncated_json_is_malformed(
        key_seed in any::<[u8; 32]>(),
        suffix in "[a-z0-9]{1,16}",
    ) {
        let dispatch = ProfileDispatch::default();
        let original_marker = format!("orig-{suffix}");
        let tampered_marker = format!("edit-{suffix}");
        let Ok(artifact) = SignedArtifact::sign(
            &SigningKey::from_bytes(&key_seed),
            1,
            "",
            "audit.note",
            serde_json::json!({ "marker": original_marker }),
        ) else {
            return Err(TestCaseError::fail("sign failed"));
        };
        let Ok(json_str) = serde_json::to_string(&artifact) else {
            return Err(TestCaseError::fail("to_string failed"));
        };
        let tampered = json_str.replacen(&original_marker, &tampered_marker, 1);
        prop_assert!(matches!(
            verify_record(tampered.as_bytes(), &dispatch),
            Err(OldBytesError::Unverified(_))
        ));

        let truncated = &json_str.as_bytes()[..json_str.len() / 2];
        prop_assert!(matches!(
            verify_record(truncated, &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }
}

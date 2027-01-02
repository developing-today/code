#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based tests for [`id_sync::old_bytes`] import contract invariants.
//!
//! Covers legacy signed artifact verification, BLAKE3 digest and original-byte
//! preservation, [`VerifiedRecord::derive`] provenance checks, tamper rejection,
//! invalid profile rejection, and [`MAX_RECORD_BYTES`] size enforcement.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn ascii_ident_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

proptest! {
    #[test]
    fn legacy_artifact_verifies_preserving_profile_digest_bytes_and_derivation(
        seed in any::<[u8; 32]>(),
        seq in any::<u64>(),
        kind in ascii_ident_strategy(),
        title in ascii_ident_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            seq,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        ) else {
            return Err(TestCaseError::fail("signing valid artifact must succeed"));
        };
        let Ok(bytes) = serde_json::to_vec(&artifact) else {
            return Err(TestCaseError::fail("serializing artifact must succeed"));
        };

        let Ok(record) = verify_record(&bytes, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("valid legacy artifact must verify"));
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let Ok(derived) = record.derive("audit-len/v1", |profile, raw| {
            Ok::<_, ()>((profile, raw.len()))
        }) else {
            return Err(TestCaseError::fail("infallible derivation must succeed"));
        };
        prop_assert!(derived.derived_from(&record));
        prop_assert_eq!(derived.source_digest, *record.digest());
        prop_assert_eq!(derived.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(derived.derivation, "audit-len/v1");
        prop_assert_eq!(derived.view, (RecordProfile::LegacyArtifactJson, bytes.len()));
    }

    #[test]
    fn tampered_legacy_artifact_payload_is_rejected_as_unverified(
        seed in any::<[u8; 32]>(),
        seq in any::<u64>(),
        kind in ascii_ident_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            seq,
            "",
            &kind,
            serde_json::json!({ "marker": "old-bytes-aaaa" }),
        ) else {
            return Err(TestCaseError::fail("signing valid artifact must succeed"));
        };
        let Ok(json) = serde_json::to_string(&artifact) else {
            return Err(TestCaseError::fail("serializing artifact must succeed"));
        };
        let tampered = json.replacen("old-bytes-aaaa", "old-bytes-aaab", 1);
        prop_assert_ne!(tampered.as_bytes(), json.as_bytes());

        let result = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(result, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn derived_view_rejects_different_verified_record(
        seed in any::<[u8; 32]>(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
        kind in ascii_ident_strategy(),
    ) {
        prop_assume!(seq_a != seq_b);
        let key = SigningKey::from_bytes(&seed);

        let Ok(art_a) = SignedArtifact::sign(&key, seq_a, "", &kind, serde_json::json!({"n": 1}))
        else {
            return Err(TestCaseError::fail("signing art_a must succeed"));
        };
        let Ok(art_b) = SignedArtifact::sign(&key, seq_b, "", &kind, serde_json::json!({"n": 2}))
        else {
            return Err(TestCaseError::fail("signing art_b must succeed"));
        };
        let Ok(bytes_a) = serde_json::to_vec(&art_a) else {
            return Err(TestCaseError::fail("serializing art_a must succeed"));
        };
        let Ok(bytes_b) = serde_json::to_vec(&art_b) else {
            return Err(TestCaseError::fail("serializing art_b must succeed"));
        };

        let dispatch = ProfileDispatch::default();
        let Ok(rec_a) = verify_record(&bytes_a, &dispatch) else {
            return Err(TestCaseError::fail("verifying rec_a must succeed"));
        };
        let Ok(rec_b) = verify_record(&bytes_b, &dispatch) else {
            return Err(TestCaseError::fail("verifying rec_b must succeed"));
        };

        let Ok(view_a) = rec_a.derive("id/v1", |_, raw| Ok::<_, ()>(raw.len())) else {
            return Err(TestCaseError::fail("deriving view_a must succeed"));
        };
        prop_assert!(view_a.derived_from(&rec_a));
        prop_assert!(!view_a.derived_from(&rec_b));
    }

    #[test]
    fn ascii_letter_prefixed_garbage_is_rejected(
        prefix in b'a'..=b'z',
        tail in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut bytes = Vec::with_capacity(tail.len() + 1);
        bytes.push(prefix);
        bytes.extend_from_slice(&tail);
        prop_assert!(verify_record(&bytes, &ProfileDispatch::default()).is_err());
    }
}

#[test]
fn empty_and_oversized_records_return_expected_errors() {
    let dispatch = ProfileDispatch::default();
    assert!(matches!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(_))
    ));

    let oversized = vec![0u8; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &dispatch),
        Err(OldBytesError::TooLarge)
    );
}

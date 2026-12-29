//! Property-based tests for `old_bytes` (#22976).
//!
//! Covers legacy signed-artifact verification with profile/digest/original-bytes
//! preservation, `DerivedView` provenance checks, tamper rejection, and
//! bounded-size / arbitrary-byte failure safety.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

proptest! {
    #[test]
    fn legacy_artifact_verify_record_and_derive_invariants(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..=100_000,
        prev in "[a-f0-9]{0,16}",
        kind in "[a-z.]{1,16}",
        title in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let artifact = match SignedArtifact::sign(
            &key,
            seq,
            &prev,
            &kind,
            serde_json::json!({ "title": title }),
        ) {
            Ok(a) => a,
            Err(e) => {
                prop_assert!(false, "sign failed: {:?}", e);
                return Ok(());
            }
        };
        let bytes = match serde_json::to_vec(&artifact) {
            Ok(b) => b,
            Err(e) => {
                prop_assert!(false, "serialize failed: {:?}", e);
                return Ok(());
            }
        };

        let dispatch = ProfileDispatch::default();
        let record = match verify_record(&bytes, &dispatch) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "verify_record failed: {:?}", e);
                return Ok(());
            }
        };
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let derived = match record.derive("r134-test/v1", |profile, raw| {
            Ok::<(RecordProfile, usize), ()>((profile, raw.len()))
        }) {
            Ok(v) => v,
            Err(()) => {
                prop_assert!(false, "derive unexpectedly failed");
                return Ok(());
            }
        };
        prop_assert!(derived.derived_from(&record));
        prop_assert_eq!(derived.source_digest, *record.digest());
        prop_assert_eq!(derived.source_profile, record.profile());
        prop_assert_eq!(derived.view, (RecordProfile::LegacyArtifactJson, bytes.len()));

        // A second record with a different seq must not match `derived_from`.
        let other_artifact = match SignedArtifact::sign(
            &key,
            seq.wrapping_add(1),
            &prev,
            &kind,
            serde_json::json!({ "title": "other" }),
        ) {
            Ok(a) => a,
            Err(e) => {
                prop_assert!(false, "other sign failed: {:?}", e);
                return Ok(());
            }
        };
        let other_bytes = match serde_json::to_vec(&other_artifact) {
            Ok(b) => b,
            Err(e) => {
                prop_assert!(false, "other serialize failed: {:?}", e);
                return Ok(());
            }
        };
        let other_record = match verify_record(&other_bytes, &dispatch) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "other verify failed: {:?}", e);
                return Ok(());
            }
        };
        prop_assert!(!derived.derived_from(&other_record));
    }

    #[test]
    fn tampered_legacy_artifact_fails_verification(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..=100_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut artifact = match SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({ "body": "original" }),
        ) {
            Ok(a) => a,
            Err(e) => {
                prop_assert!(false, "sign failed: {:?}", e);
                return Ok(());
            }
        };
        artifact.seq = artifact.seq.wrapping_add(1);
        let tampered_bytes = match serde_json::to_vec(&artifact) {
            Ok(b) => b,
            Err(e) => {
                prop_assert!(false, "serialize failed: {:?}", e);
                return Ok(());
            }
        };
        let res = verify_record(&tampered_bytes, &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_reject_unsigned_inputs(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let res = verify_record(&raw, &ProfileDispatch::default());
        prop_assert!(res.is_err());
    }
}

#[test]
fn record_exceeding_max_bytes_returns_too_large() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );
}
